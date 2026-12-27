# Changelog — POCO M4 Pro 5G (evergreen / evergo) adaptation

## Credits

- **Original project:** [hoshikv/oplus_vibrator-aidl](https://github.com/hoshikv/oplus_vibrator-aidl) by **hoshikv** — Rust AIDL `IVibrator` V3 HAL with the OPlus/ColorOS `IOplusVibrator` extension, RichTap/HEnvelope handling, synthesis code and AIDL definitions.
- **License:** MIT (upstream `LICENSE` retained). The AOSP vibrator AIDL definitions keep their original Apache-2.0 headers.
- **Device references:** [Xiaomi-MT6833/kernel_xiaomi_evergo](https://github.com/Xiaomi-MT6833/kernel_xiaomi_evergo) (`drivers/misc/aw8697_haptic`) and [Xiaomi-MT6833/device_xiaomi_everpal](https://github.com/Xiaomi-MT6833/device_xiaomi_everpal).

## Changes for evergreen / evergo

- Replaced the Qualcomm `qcom-hv-haptics` FF backend in `src/motor.rs` with an AW8697 sysfs backend for the evergreen kernel (`CONFIG_AW8697_HAPTIC=y`, `aw8697_haptic@5a` on `&i2c9`).
- Auto-detects `/sys/bus/i2c/devices/9-005a`, the driver symlink (`/sys/bus/i2c/drivers/aw8697_haptic/9-005a`) and scans I²C as fallback; `VIBRATOR_SYSFS` overrides the path.
- Uses DT RAM waveforms `wf_0..wf_5` with `activate_mode=0`, CONT mode (`activate_mode=1`) for long vibration, and maps amplitude to the AW8697 `gain` range `0x1e..0x80`.
- Reads `f0_value` (side-effect free) instead of `f0`; calibration uses `cali`/`lra_resistance`.
- Maps synthesized/RichTap PCM effects to the closest AW8697 hardware waveform by duration, peak and amplitude (the evergreen AW8697 driver uses firmware RTP files rather than qcom's raw PCM FIFO).
- Updated `tools/haptic-dbg.sh` and `src/bin/ffprobe.rs` for I²C bus 9 / `aw8697_haptic`.
- Added `build.sh` which builds the release HAL and emits it as `android.hardware.vibrator-service` instead of the repository/crate name.
- Vibrator HAL release files/install paths are targeted at the `/odm` partition (`/odm/bin/hw`, `/odm/etc/init`, `/odm/etc/vintf/manifest`, `/(odm|vendor/odm)/` file contexts).
- SELinux rules/release notes are documented for vendor sepolicy 31.0 (vndk 31 / Android 12 vendor); source `.te` rules are version-agnostic.

## Notes

- Build-tested with `cargo check` on an `aarch64-linux-android` host; on-device testing is still required.
- Runtime sysfs permissions: `/sys/bus/i2c/devices/9-005a/{activate,activate_mode,duration,effect_id,index,gain,vmax}` owned by `system:system`, mode `0660`.
