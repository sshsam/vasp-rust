use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "avi", "mov", "m4v", "webm"];
const BAR_WIDTH: usize = 30;
// Wide enough to hold any progress line, so each redraw covers the previous one
const PROGRESS_LINE_WIDTH: usize = 60;

// --- JSON Deserialization Structs ---

#[derive(Deserialize, Debug)]
struct FfprobeOutput {
    streams: Option<Vec<Stream>>,
    format: Option<Format>,
}

#[derive(Deserialize, Debug)]
struct Format {
    // Seconds, as a string; missing for some files
    duration: Option<String>,
}

#[derive(Deserialize, Debug)]
struct Stream {
    index: usize,
    codec_type: Option<String>,
    channels: Option<u32>,
    // ffprobe outputs bit_rate as a string in JSON (or omits it for lossless codecs like TrueHD/DTS-HD)
    bit_rate: Option<String>,
    tags: Option<HashMap<String, String>>,
}

// --- Core Logic ---

fn get_media_info(file_path: &Path) -> Option<FfprobeOutput> {
    let output = Command::new("ffprobe")
        .args([
            "-v", "quiet",
            "-print_format", "json",
            "-show_streams",
            "-show_format",
        ])
        .arg(file_path)
        .output()
        .ok()?;

    if !output.status.success() {
        eprintln!("Error probing {:?}", file_path.file_name().unwrap_or_default());
        return None;
    }

    serde_json::from_slice(&output.stdout).ok()
}

fn find_best_english_audio(streams: &[Stream]) -> Option<usize> {
    streams
        .iter()
        .filter(|s| s.codec_type.as_deref() == Some("audio"))
        .filter(|s| {
            s.tags
                .as_ref()
                .and_then(|tags| {
                    // Check both lowercase "language" and uppercase "LANGUAGE" (common in MKVs)
                    tags.get("language").or_else(|| tags.get("LANGUAGE"))
                })
                .map(|lang| matches!(lang.to_lowercase().as_str(), "eng" | "en"))
                .unwrap_or(false)
        })
        .max_by_key(|s| {
            let channels = s.channels.unwrap_or(2);
            let bitrate = s
                .bit_rate
                .as_deref()
                .and_then(|b| b.parse::<u64>().ok())
                .unwrap_or(0);
            (channels, bitrate)
        })
        .map(|s| s.index)
}

/// Picks the ffmpeg audio encoder. WebM only allows Opus or Vorbis audio, so AAC
/// can't be used there.
fn audio_encoder(file_path: &Path) -> &'static str {
    match file_path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("webm") => "libopus",
        _ => "aac",
    }
}

fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    format!("{:02}:{:02}:{:02}", total / 3600, total / 60 % 60, total % 60)
}

/// Builds the progress line. Without a known duration there is no percentage to
/// show, so it falls back to how much of the video has been processed.
fn progress_line(done_secs: f64, duration: Option<f64>, elapsed: Duration) -> String {
    let Some(duration) = duration else {
        return format!("   {} processed", format_time(done_secs));
    };

    let fraction = (done_secs / duration).clamp(0.0, 1.0);
    let filled = (fraction * BAR_WIDTH as f64) as usize;
    let eta = if fraction > 0.0 {
        format_time(elapsed.as_secs_f64() * (1.0 - fraction) / fraction)
    } else {
        "--:--:--".to_string()
    };

    format!(
        "   [{}{}] {:>3}% ETA {}",
        "#".repeat(filled),
        "-".repeat(BAR_WIDTH - filled),
        (fraction * 100.0) as u32,
        eta
    )
}

fn draw_progress(line: &str) {
    print!("\r{:<width$}", line, width = PROGRESS_LINE_WIDTH);
    let _ = io::stdout().flush();
}

/// Runs an ffmpeg command, drawing a progress bar while it works.
/// Returns the exit status and everything ffmpeg wrote to stderr.
fn run_with_progress(
    command: &mut Command,
    duration: Option<f64>,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let mut stderr = child.stderr.take().expect("stderr is piped");

    // Drain stderr separately so ffmpeg can't block on a full pipe
    let stderr_reader = thread::spawn(move || {
        let mut buffer = Vec::new();
        let _ = stderr.read_to_end(&mut buffer);
        buffer
    });

    // Skip the bar when output is redirected, to keep logs readable
    let show_progress = io::stdout().is_terminal();
    let start = Instant::now();
    if show_progress {
        draw_progress(&progress_line(0.0, duration, start.elapsed()));
    }

    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        // The value is "N/A" until the first packet is written
        let done_us = line
            .strip_prefix("out_time_us=")
            .and_then(|v| v.trim().parse::<i64>().ok());
        if let (true, Some(us)) = (show_progress, done_us) {
            let done_secs = us as f64 / 1_000_000.0;
            draw_progress(&progress_line(done_secs, duration, start.elapsed()));
        }
    }

    let status = child.wait();
    if show_progress {
        // Erase the bar so the result message takes its place
        draw_progress("");
        print!("\r");
        let _ = io::stdout().flush();
    }

    Ok((status?, stderr_reader.join().unwrap_or_default()))
}

fn process_video(file_path: &Path, position: usize, total: usize) {
    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown");

    println!("\n[{}/{}] Processing: {}", position, total, file_name);

    let media_info = match get_media_info(file_path) {
        Some(info) => info,
        None => {
            println!("Skipping {} due to probe failure.", file_name);
            return;
        }
    };

    let duration = media_info
        .format
        .and_then(|f| f.duration)
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| *d > 0.0);

    let streams = match media_info.streams {
        Some(s) => s,
        None => {
            println!("Skipping {}: no streams found.", file_name);
            return;
        }
    };

    let best_audio_index = match find_best_english_audio(&streams) {
        Some(idx) => idx,
        None => {
            println!("-> Warning: No English audio track found for {}. Skipping.", file_name);
            return;
        }
    };

    println!("-> Selected English audio stream index: {}", best_audio_index);

    let temp_path = file_path.with_file_name(format!("temp_{}", file_name));

    let mut command = Command::new("ffmpeg");
    command
        .args(["-y", "-nostats", "-progress", "pipe:1", "-i"])
        .arg(file_path)
        .args([
            "-map", "0:v:0",
            "-map", &format!("0:{}", best_audio_index),
            "-c:v", "copy",
            "-c:a", audio_encoder(file_path),
            "-b:a", "192k",
            "-ac", "2",
            "-ar", "48000",
            "-map_metadata", "-1",
            "-map_chapters", "-1",
        ])
        .arg(&temp_path);

    match run_with_progress(&mut command, duration) {
        Ok((status, _)) if status.success() => {
            // Calculate sizes and atomically replace original file
            let orig_size = fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);
            let new_size = fs::metadata(&temp_path).map(|m| m.len()).unwrap_or(0);
            let saved_bytes = orig_size as i64 - new_size as i64;
            let saved_mb = saved_bytes as f64 / (1024.0 * 1024.0);

            if let Err(e) = fs::rename(&temp_path, file_path) {
                eprintln!("-> Failed to replace original file: {}", e);
                let _ = fs::remove_file(&temp_path);
            } else {
                println!("-> Success! Saved {:.2} MB ({} bytes).", saved_mb, saved_bytes);
            }
        }
        Ok((_, stderr)) => {
            eprintln!("-> Error processing {} with ffmpeg.", file_name);
            eprintln!("-> FFmpeg Error Output:\n{}", String::from_utf8_lossy(&stderr));
            let _ = fs::remove_file(&temp_path);
        }
        Err(e) => {
            eprintln!("-> Failed to execute ffmpeg: {}", e);
            let _ = fs::remove_file(&temp_path);
        }
    }
}

fn main() {
    let current_dir = Path::new(".");
    let mut video_files: Vec<PathBuf> = Vec::new();

    if let Ok(entries) = fs::read_dir(current_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    if VIDEO_EXTENSIONS.contains(&ext.to_lowercase().as_str()) {
                        video_files.push(path);
                    }
                }
            }
        }
    }

    if video_files.is_empty() {
        println!("No supported video files found in the current directory.");
        return;
    }

    // Sort files alphabetically for predictable queue ordering
    video_files.sort();

    println!("Found {} video file(s) to process. Queuing one by one...", video_files.len());

    for (i, video_file) in video_files.iter().enumerate() {
        process_video(video_file, i + 1, video_files.len());
    }

    println!("\nAll tasks completed!");
}
