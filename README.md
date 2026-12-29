> ## 📢 Try btser-vasp — new & improved!
>
> **vasp** has been combined with [btser](https://github.com/sambrim/btser) into a single, recursive tool: **[btser-vasp](https://github.com/sambrim/btser-vasp)**. It renames your episodes *and* normalizes their audio in one pass, and now works recursively through all sub-folders. Check it out! 🚀

---

# Video Audio Stream Processor

A lightweight Rust utility designed to automate the processing of video files in your local directory. It scans for supported video files, automatically identifies the highest-quality English audio track, converts it to stereo AAC (Opus for `.webm`), and strips unnecessary metadata and chapters-all while copying the video stream without any quality loss.

---

## Features

* **Automatic Audio Selection:** Scans all audio streams, filters for English tracks (`eng`, `en`), and picks the best one based on channel count and bitrate.
* **Lossless Video Copying:** Uses FFmpeg stream copy (`-c:v copy`) for the video track, ensuring zero quality degradation and fast processing times.
* **Audio Normalization:** Converts selected audio to AAC stereo (`2 channels`, `192 kbps`, `48 kHz`). `.webm` files use Opus instead, since the format does not support AAC.
* **Progress Indicator:** Shows a live progress bar with percentage and estimated time remaining for each file, plus its position in the queue.
* **Clean Up:** Automatically strips global metadata and chapters to keep your files neat.
* **Safe Processing:** Processes videos using a temporary file and replaces the original only after a successful conversion, cleaning up after itself if any errors occur.

---

## Prerequisites

Before running the script, make sure you have the following installed on your system:

* **FFmpeg & FFprobe:** Must be installed and added to your system's environment variables (PATH) so they can be executed from the command line.

---

## Download and Run

1. Download the file for your system from the [latest release](https://github.com/sshsam/vasp-rust/releases/latest) and extract it:
   * **Windows:** `vasp-windows-x86_64.zip`
   * **macOS (Apple silicon):** `vasp-macos-arm64.tar.gz`
   * **macOS (Intel):** `vasp-macos-x86_64.tar.gz`
   * **Linux:** `vasp-linux-x86_64.tar.gz`
2. Open a terminal in the folder that holds your videos and run the extracted `vasp` program from there, using its full path. It processes every supported video in that folder and **replaces the originals**.

The programs are not code-signed, so Windows or macOS may warn you the first time you run one.

To build from source instead, install [Rust](https://rustup.rs) and run `cargo build --release`. The program is written to `target/release/`.

---

## Supported Formats

The script automatically detects and processes files with the following extensions:
* `.mp4`
* `.mkv`
* `.avi`
* `.mov`
* `.m4v`
* `.webm`
---
