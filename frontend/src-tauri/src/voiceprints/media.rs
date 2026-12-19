use std::{path::Path, process::Stdio, time::Duration};
use zeroize::Zeroizing;

use super::model::{MAX_SECONDS, MIN_SECONDS, SAMPLE_RATE};

pub(super) fn excerpt(start: f64, end: f64) -> Option<(f64, f64)> {
    let duration = end - start;
    if !start.is_finite() || !end.is_finite() || start < 0.0 || duration < MIN_SECONDS {
        return None;
    }
    let length = duration.min(MAX_SECONDS);
    Some((start + (duration - length) / 2.0, length))
}

pub(super) async fn decode_clip(
    file: &Path,
    start: f64,
    duration: f64,
) -> Result<Zeroizing<Vec<f32>>, String> {
    let Some(ffmpeg) = crate::audio::ffmpeg::find_ffmpeg_path() else {
        return Err("FFmpeg is needed to read the local audio sample.".into());
    };
    if !tokio::fs::metadata(file)
        .await
        .is_ok_and(|meta| meta.is_file())
    {
        return Err("The selected audio file is unavailable.".into());
    }
    let mut command = tokio::process::Command::new(ffmpeg);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let output = tokio::time::timeout(
        Duration::from_secs(12),
        command
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-format_whitelist",
                "mov,mp3,wav,flac,ogg,aac,matroska,webm,asf",
                "-ss",
                &format!("{start:.6}"),
                "-threads",
                "1",
                "-i",
            ])
            .arg(file)
            .args([
                "-t",
                &format!("{duration:.6}"),
                "-vn",
                "-sn",
                "-dn",
                "-map",
                "0:a:0",
                "-ac",
                "1",
                "-ar",
                &SAMPLE_RATE.to_string(),
                "-f",
                "f32le",
                "pipe:1",
            ])
            .output(),
    )
    .await
    .map_err(|_| "Reading the audio sample took too long.".to_string())?
    .map_err(|_| "Could not start the local audio decoder.".to_string())?;
    let raw = Zeroizing::new(output.stdout);
    if !output.status.success()
        || raw.len() % 4 != 0
        || raw.len() > (MAX_SECONDS * SAMPLE_RATE as f64) as usize * 4
    {
        return Err("Could not decode the selected audio sample.".into());
    }
    Ok(Zeroizing::new(
        raw.chunks_exact(4)
            .map(|sample| f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_and_bounds_the_excerpt_inside_the_saved_segment() {
        assert_eq!(excerpt(0.0, 2.0), Some((0.0, 2.0)));
        assert_eq!(excerpt(24.0, 34.0), Some((27.0, 4.0)));
        assert_eq!(excerpt(5.0, 6.0), None);
        assert_eq!(excerpt(8.0, 7.0), None);
        assert_eq!(excerpt(f64::NAN, 7.0), None);
        assert_eq!(excerpt(-5.0, 7.0), None);
    }
}
