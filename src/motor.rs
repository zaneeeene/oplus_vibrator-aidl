//! AW8697 (`aw8697_haptic`) sysfs backend for POCO M4 Pro 5G (evergreen/evergo).
//!
//! The evergreen kernel binds an AW8697 LRA driver on I2C bus 9 at address 0x5a:
//!   /sys/bus/i2c/devices/9-005a/
//! The driver can also be reached through:
//!   /sys/bus/i2c/drivers/aw8697_haptic/9-005a/
//!
//! Relevant nodes used here (all created by drivers/misc/aw8697_haptic/aw8697.c):
//!   activate      0 = stop, 1 = start work routine
//!   activate_mode 0 = RAM waveform, 1 = CONT, 2 = RTP, 3 = RAM loop
//!   effect_id     0..9 predefined waveforms from the DT (wf_0..wf_9)
//!   duration      milliseconds used by CONT / RAM loop modes
//!   gain          0x1e..0x80 output level (AW8697_HAPTIC_MEDIUM_MAGNITUDE = 0x50)
//!
//! DT waveform map on evergreen:
//!   0 = CLICK       1 = DOUBLE CLICK   2 = TICK         3 = THUD
//!   4 = POP         5 = HEAVY CLICK    6..9 = spare/generic

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub const SAMPLE_RATE: u32 = 24_000;

const AW8697_EFFECT_CLICK: i16 = 0;
const AW8697_EFFECT_DOUBLE_CLICK: i16 = 1;
const AW8697_EFFECT_TICK: i16 = 2;
const AW8697_EFFECT_THUD: i16 = 3;
const AW8697_EFFECT_POP: i16 = 4;
const AW8697_EFFECT_HEAVY_CLICK: i16 = 5;
const AW8697_EFFECT_MAX: i16 = 9;

const MODE_RAM: u8 = 0;
const MODE_CONT: u8 = 1;

/// Driver maps FF thresholds to 0x1e (light) .. 0x80 (strong); use the same range.
const GAIN_MIN: u8 = 0x1e;
const GAIN_MAX: u8 = 0x80;

const DEFAULT_F0_RAW: i32 = 1700;

pub struct Motor {
    sysfs_dir: PathBuf,
    f0_hz: f32,
    f0_raw: i32,
    lra_resistance: i32,
    last_gain: Option<u8>,
    active: bool,
}

impl Motor {
    pub fn open() -> io::Result<Motor> {
        let sysfs_dir = find_aw8697_dir().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "no AW8697 haptic sysfs directory found (expected i2c 9-005a)",
            )
        })?;

        // f0_value is a read-only cached value; reading `f0` would trigger a calibration.
        let f0_raw = read_sysfs_i32(&sysfs_dir, "f0_value").unwrap_or(DEFAULT_F0_RAW);
        let f0_hz = normalize_f0(f0_raw);

        let mut m = Motor {
            sysfs_dir,
            f0_hz,
            f0_raw,
            lra_resistance: 0,
            last_gain: None,
            active: false,
        };
        // Keep the same startup defaults the stock evergreen haptic HAL expects.
        let _ = m.write_node("index", "0");
        let _ = m.write_node("activate_mode", MODE_RAM.to_string());
        let _ = m.write_node("activate", "0");
        let _ = m.set_hw_gain(1.0);
        crate::alogi!(
            "aw8697 motor opened (evergreen): path={} f0={:.1}Hz (raw={})",
            m.sysfs_dir.display(),
            m.f0_hz,
            m.f0_raw
        );
        Ok(m)
    }

    pub fn f0_hz(&self) -> f32 {
        self.f0_hz
    }

    pub fn f0_raw(&self) -> i32 {
        self.f0_raw
    }

    pub fn lra_resistance(&self) -> i32 {
        self.lra_resistance
    }

    pub fn needs_rtp_idle_stop(&self) -> bool {
        false
    }

    /// Trigger the driver's LRA f0 calibration (`cali` node) and refresh cached values.
    pub fn calibrate(&mut self) {
        if let Ok(raw) = fs::read_to_string(self.sysfs_dir.join("cali")) {
            if let Some(v) = first_int(&raw) {
                if v > 50 {
                    self.f0_raw = v;
                    self.f0_hz = normalize_f0(v);
                }
            }
        }
        if let Some(v) = read_sysfs_i32(&self.sysfs_dir, "f0_value") {
            if v > 50 {
                self.f0_raw = v;
                self.f0_hz = normalize_f0(v);
            }
        }
        if let Some(r) = read_sysfs_i32(&self.sysfs_dir, "lra_resistance") {
            self.lra_resistance = r;
        }
    }

    /// Maps normalized amplitude 0.0..=1.0 to AW8697 gain register range 0x1e..=0x80.
    pub fn set_hw_gain(&mut self, amp: f32) -> io::Result<()> {
        let a = amp.clamp(0.0, 1.0);
        // Perceptual curve: quiet taps stay subtle, max stays at the driver's 0x80 ceiling.
        let gain = (GAIN_MIN as f32
            + (GAIN_MAX - GAIN_MIN) as f32 * a.powf(1.5))
            .round()
            .clamp(GAIN_MIN as f32, GAIN_MAX as f32) as u8;
        if self.last_gain == Some(gain) {
            return Ok(());
        }
        self.write_node("gain", format!("0x{:02x}", gain))?;
        self.last_gain = Some(gain);
        Ok(())
    }

    pub fn idle_relax_rtp(&mut self) {
        // AW8697 handles end-of-waveform in the kernel; nothing to relax from userspace.
    }

    pub fn stop(&mut self) {
        if self.active || self.sysfs_dir.join("activate").exists() {
            let _ = self.write_node("activate", "0");
        }
        self.active = false;
    }

    /// Plays continuous vibration using AW8697 CONT mode for `duration_ms`.
    pub fn play_constant(&mut self, duration_ms: u16, amp: f32) -> io::Result<()> {
        let a = amp.clamp(0.0, 1.0);
        if a <= 0.001 || duration_ms == 0 {
            self.stop();
            return Ok(());
        }
        self.set_hw_gain(a)?;
        let dur = (duration_ms as u32).max(10);
        self.write_node("duration", dur.to_string())?;
        self.write_node("activate_mode", MODE_CONT.to_string())?;
        self.write_node("activate", "1")?;
        self.active = true;
        Ok(())
    }

    /// Plays a predefined DT RAM waveform (effect_id 0..=9 from wf_0..wf_9).
    pub fn play_ram(&mut self, ram_effect_id: i16, amp: f32) -> io::Result<()> {
        let a = amp.clamp(0.0, 1.0);
        if a <= 0.001 {
            self.stop();
            return Ok(());
        }
        let effect_id = ram_effect_id.clamp(0, AW8697_EFFECT_MAX);
        self.set_hw_gain(a)?;
        // The AW8697 work routine stops any current playback before starting the new one.
        self.write_node("activate_mode", MODE_RAM.to_string())?;
        self.write_node("index", "0")?;
        self.write_node("effect_id", effect_id.to_string())?;
        self.write_node("activate", "1")?;
        self.active = true;
        Ok(())
    }

    /// Plays a PCM buffer by mapping it onto the closest AW8697 hardware waveform.
    ///
    /// AW8697 on evergreen is wired to firmware RTP files rather than the raw PCM FIFO
    /// exposed by qcom-hv-haptics, so preserving the exact RichTap PCM is not possible
    /// without loading firmware. The duration/peak heuristics keep Android and OPlus
    /// haptics distinct and latency-free.
    pub fn play_pcm_cancellable(
        &mut self,
        pcm: &[i8],
        amp: f32,
        gen_arc: &Arc<AtomicU64>,
        expected_gen: u64,
    ) -> io::Result<()> {
        let a = amp.clamp(0.0, 1.0);
        if a <= 0.001 || pcm.is_empty() {
            self.stop();
            return Ok(());
        }
        if gen_arc.load(Ordering::SeqCst) != expected_gen {
            return Ok(());
        }

        let dur_ms = ((pcm.len() as u64 * 1000) / SAMPLE_RATE as u64).max(1);
        let peak = pcm
            .iter()
            .map(|&s| (s as i16).abs())
            .max()
            .unwrap_or(0) as i32;

        // Long continuous effects (ringtone haptics, compose ramps, etc.) use CONT mode.
        if dur_ms > 260 {
            return self.play_constant(dur_ms.min(u16::MAX as u64) as u16, a);
        }

        let effect_id = match (dur_ms, peak, a) {
            (0..=18, _, _) => AW8697_EFFECT_TICK,
            (19..=35, 0..=55, _) => AW8697_EFFECT_TICK,
            (19..=35, _, _) => AW8697_EFFECT_CLICK,
            (36..=55, _, _) => AW8697_EFFECT_POP,
            (56..=120, 0..=70, _) => AW8697_EFFECT_DOUBLE_CLICK,
            (56..=120, _, x) if x >= 0.78 => AW8697_EFFECT_HEAVY_CLICK,
            (56..=120, _, _) => AW8697_EFFECT_THUD,
            (121..=260, 0..=70, _) => AW8697_EFFECT_CLICK,
            (121..=260, _, x) if x >= 0.78 => AW8697_EFFECT_HEAVY_CLICK,
            (121..=260, _, _) => AW8697_EFFECT_THUD,
            _ => AW8697_EFFECT_CLICK,
        };

        if gen_arc.load(Ordering::SeqCst) != expected_gen {
            return Ok(());
        }
        self.play_ram(effect_id, a)
    }

    fn write_node(&self, node: &str, value: impl AsRef<[u8]>) -> io::Result<()> {
        let path = self.sysfs_dir.join(node);
        let mut f = OpenOptions::new().write(true).open(&path)?;
        // A single write avoids partial writes on sysfs attribute stores.
        f.write_all(value.as_ref())?;
        Ok(())
    }
}

impl Drop for Motor {
    fn drop(&mut self) {
        let _ = self.write_node("activate", "0");
    }
}

fn normalize_f0(raw: i32) -> f32 {
    if raw > 500 {
        raw as f32 / 10.0
    } else if raw > 50 {
        raw as f32
    } else {
        170.0
    }
}

fn first_int(raw: &str) -> Option<i32> {
    raw.split(|c: char| !c.is_ascii_digit() && c != '-')
        .find(|s| !s.is_empty() && *s != "-")
        .and_then(|s| s.parse::<i32>().ok())
}

fn read_sysfs_i32(dir: &Path, node: &str) -> Option<i32> {
    let raw = fs::read_to_string(dir.join(node)).ok()?;
    first_int(&raw)
}

fn has_aw8697_nodes(dir: &Path) -> bool {
    dir.join("activate").exists()
        && dir.join("activate_mode").exists()
        && dir.join("effect_id").exists()
        && dir.join("gain").exists()
}

fn name_looks_like_aw8697(dir: &Path) -> bool {
    match fs::read_to_string(dir.join("name")) {
        Ok(name) => {
            let lower = name.to_ascii_lowercase();
            lower.contains("aw8697") || lower.contains("awinic") || lower.contains("aw869x")
        }
        Err(_) => true,
    }
}

fn env_sysfs() -> Option<PathBuf> {
    std::env::var("VIBRATOR_SYSFS")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn find_aw8697_dir() -> Option<PathBuf> {
    if let Some(dir) = env_sysfs() {
        if has_aw8697_nodes(&dir) {
            return Some(dir);
        }
    }

    // Known path for evergreen/evergo: i2c bus 9, address 0x5a.
    // Do not require the driver name here: i2c client `name` may just be "9-005a".
    for p in [
        "/sys/bus/i2c/devices/9-005a",
        "/sys/bus/i2c/drivers/aw8697_haptic/9-005a",
        "/sys/bus/i2c/drivers/awinic_haptic/9-005a",
        "/sys/bus/i2c/drivers/aw8697_haptic/2-005a",
        "/sys/bus/i2c/drivers/awinic_haptic/2-005a",
        "/sys/bus/i2c/devices/2-005a",
    ] {
        let dir = PathBuf::from(p);
        if has_aw8697_nodes(&dir) {
            return Some(dir);
        }
    }

    // Fallback: scan every I2C device for the AW8697 sysfs surface.
    let entries = fs::read_dir("/sys/bus/i2c/devices").ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| has_aw8697_nodes(p) && name_looks_like_aw8697(p))
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}
