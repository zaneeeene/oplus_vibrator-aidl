# oplus_vibrator-aidl

Rust AIDL vibrator HAL for the POCO M4 Pro 5G (`evergreen` / `evergo`, MediaTek
MT6833) using the `aw8697_haptic` / AW8697 sysfs driver on I2C 9-005a.
It implements Android's `android.hardware.vibrator.IVibrator` HAL and exposes an
OPlus/ColorOS vibrator extension on the same binder.

> This branch replaces the upstream Qualcomm `qcom-hv-haptics` backend with an
> AW8697 sysfs backend matching the evergreen kernel (`drivers/misc/aw8697_haptic`).
> See the "POCO M4 Pro 5G" section below for paths, permissions and limitations.

The main service is registered as:

```
android.hardware.vibrator.IVibrator/default
```

The OPlus extension is attached to that binder and is also registered as a
standalone service:

```
vendor.oplus.hardware.oplusvibrator.IOplusVibrator/default
oplus.hardware.vibrator_oplus_v1
```

The service name can be overridden with the `VIBRATOR_SERVICE_NAME` environment
variable. If an override is used, the normal `/default` instance is also
registered.

## Features

### Android vibrator HAL

- Implements `android.hardware.vibrator.IVibrator` version 3.
- Registers the default AIDL instance as `IVibrator/default`.
- Uses `rsbinder` and does not depend on `libbinder_ndk`.
- Reports callback, amplitude-control, and external-control capabilities.
- Supports timed playback through `on()` and completion callbacks.
- Supports predefined effects through `perform()` and callback completion.
- Supports `off()`, amplitude changes, and external control.
- Generates completion callbacks with generation tracking so stale callbacks
  are not delivered after a newer command or a cancel.
- Implements composition by converting the requested primitive sequence into a
  single timed motor command.
- Provides primitive lists, primitive durations, effect lists, and fixed motor
  metadata for the framework.
- Reports no supported braking mechanisms.
- Returns an unsupported-operation error for vendor effects.

Supported predefined effects:

| Effect | Duration | Motor routing |
|---|---:|---|
| `CLICK` | 60 ms | click waveform |
| `DOUBLE_CLICK` | 130 ms | click waveform |
| `TICK` | 25 ms | light-tick waveform |
| `THUD` | 110 ms | click waveform |
| `POP` | 35 ms | click waveform |
| `HEAVY_CLICK` | 80 ms | heavy-click waveform |
| `TEXTURE_TICK` | 12 ms | light-tick waveform |
| `RINGTONE_1` through `RINGTONE_15` | 200 ms | ringtone waveform |

`EffectStrength::LIGHT`, `MEDIUM`, and `STRONG` scale the effect amplitude to
`0.6`, `0.85`, and `1.0`.

### Amplitude behavior

- Tracks the current amplitude in shared state.
- Remaps the framework slider range so the lowest framework step starts at a
  thinner `0.5` amplitude and the highest step remains at `2.0`.
- Rescales the running motor immediately when amplitude changes.
- Applies a square-root response curve for tap effects.
- Applies a squared response curve for continuous effects.
- Supports amplitudes from `0.0` to `2.0`.

### External control

- Emulates audio-coupled ring haptics in userspace.
- Saves and restores the previous amplitude when external control is enabled or
  disabled.
- Uses a pulse/gap pattern that can be changed at runtime.
- Stops and cancels the ring loop when control is released or its generation is
  invalidated.
- Refuses to start the ring loop when no motor is attached.

Environment variables:

| Variable | Default | Purpose |
|---|---|---|
| `VIBRATOR_SERVICE_NAME` | `android.hardware.vibrator.IVibrator/default` | Primary IVibrator instance |
| `HOSHIVK_RING_PATTERN` | `60,50,60,50,60,220` | External-control pulse/gap pattern in ms |
| `HOSHIVK_RING_AMP` | `1.6` | External-control amplitude, clamped to `0.0`-`2.0` |
| `VIBRATOR_SYSFS` | auto-detected | Override AW8697 sysfs directory (default `/sys/bus/i2c/devices/9-005a`) |

### OPlus extension

- Exposes `vendor.oplus.hardware.oplusvibrator.IOplusVibrator` version 2.
- Attaches the extension to the main vibrator binder.
- Also registers standalone OPlus service names for framework compatibility.
- Implements `setVmax()`, `on()`, `off()`, `stop()`, `setAmplitude()`, and
  linear-motor on/off.
- Converts OPlus strength values from `0`-`2400` into the HAL amplitude range.
- Applies a soft response curve to OPlus strength values.
- Implements `performHe()` as a configurable burst pattern using the shared
  motor.
- Completes OPlus callbacks after stop, off, on, and burst operations.
- Provides compatibility stubs for calibration, gun controls, touch style,
  haptic-audio data, and power-on switch calls.

### Motor backend (POCO M4 Pro 5G / evergreen)

- Uses the AW8697 haptic driver on I2C bus 9 at address `0x5a`:
  `/sys/bus/i2c/devices/9-005a/` (also probes the driver symlink and scans I2C).
- Requires the `activate`, `activate_mode`, `effect_id`, `duration`, `index`,
  `gain` and `f0_value` sysfs nodes.
- `play_constant()` uses `activate_mode=1` (CONT) with the requested duration.
- `play_ram()` uses `activate_mode=0` and DT waveforms `wf_0..wf_5`
  (0 CLICK, 1 DOUBLE CLICK, 2 TICK, 3 THUD, 4 POP, 5 HEAVY CLICK).
- `play_pcm_cancellable()` maps synthesized/loaded 24 kHz PCM onto the closest
  AW8697 waveform by duration, peak and amplitude; long effects use CONT mode.
- `set_hw_gain()` maps amplitude `0.0..1.0` onto the driver's `0x1e..0x80`
  gain range. `f0` is read from `f0_value` (reading `f0` would recalibrate).
- The motor is optional: if the sysfs directory is missing the service stays up
  and vibration calls become no-ops. `VIBRATOR_SYSFS` can override the path.

### Logging and diagnostics

- Logs through `liblog` with the tag `hoshikv-vibrator-rs`.
- Provides info, debug, and error macros.
- Includes `tools/haptic-dbg.sh` for direct sysfs testing without binder.
- Includes an `ffprobe` helper binary for probing the haptic input device and
  force-feedback ioctl layout.

Haptic debug commands:

```bash
./tools/haptic-dbg.sh status
./tools/haptic-dbg.sh scan
./tools/haptic-dbg.sh map
./tools/haptic-dbg.sh tap 1.0 60
./tools/haptic-dbg.sh loop 2000 1.0
./tools/haptic-dbg.sh amplitude 1.0 60
./tools/haptic-dbg.sh play 1 60 0x50 0xB4
./tools/haptic-dbg.sh sweep
./tools/haptic-dbg.sh off
```

### Compatibility stubs

The HAL exposes the full AIDL surface expected by the framework, but some
advanced APIs are intentionally limited:

- `composePwle()` and `composePwleV2()` are accepted and return success without
  generating a waveform.
- Frequency-to-acceleration maps are empty.
- PWLE duration and composition limits return `-1`.
- Always-on methods exist, but always-on control is not advertised in the
  capability mask.
- Vendor effects return `EX_UNSUPPORTED_OPERATION`.
- The OPlus calibration, gun, and touch-style calls are no-ops or fixed values.

## Project structure

```
.
├── aidl/
│   ├── android/hardware/vibrator/      # IVibrator V3 interfaces and types
│   ├── android/os/PersistableBundle.aidl
│   └── vendor/
│       ├── aac/hardware/richtap/vibrator/
│       │   └── IRichtapCallback.aidl
│       └── oplus/hardware/oplusvibrator/
│           └── IOplusVibrator.aidl     # OPlus extension, version 2
├── src/
│   ├── main.rs                         # binder registration and service setup
│   ├── service.rs                      # IVibrator implementation and ring loop
│   ├── motor.rs                        # awinic_haptic sysfs backend
│   ├── oplus.rs                        # IOplusVibrator implementation
│   ├── log.rs                          # Android liblog bindings and macros
│   └── bin/ffprobe.rs                  # force-feedback ioctl probe
├── tools/
│   └── haptic-dbg.sh                   # sysfs debug and test tool
├── build.rs                            # AIDL code generation
├── Cargo.toml
├── Cargo.lock
├── .gitignore
└── README.md
```

## Build

Requirements:

- Rust toolchain with Cargo.
- Android NDK.
- `aarch64-linux-android` target support.

This repository does not include a `.cargo/config.toml`. Pass the NDK linker
through the environment:

```bash
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=/opt/android-ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android28-clang \
cargo build --release --target aarch64-linux-android
```

Outputs:

```
target/aarch64-linux-android/release/vibrator-service
target/aarch64-linux-android/release/ffprobe
```

The AIDL binding for `IVibrator` is generated at version 3. The OPlus extension
is generated at version 2. Both use synchronous binder methods.

## Deployment notes

- The service is a 64-bit Android executable for Android 28 or newer.
- It needs read/write access to the AW8697 I2C sysfs directory
  (`/sys/bus/i2c/devices/9-005a/`), normally owned by `system` with mode `0660`.
- It needs permission to register binder services.
- SELinux policy must allow both the sysfs access and binder registration.
- No init service definition or vendor makefile is included.
- Start the binary from the vendor init configuration used by the target ROM.
- The service keeps running without a motor, but vibration calls become no-ops.

## Compatibility

This branch targets the POCO M4 Pro 5G / Redmi Note 11T 5G / Redmi Note 11S 5G
MT6833 family (`evergreen`, `evergo`, `everpal`, `opal`) whose kernel enables
`CONFIG_AW8697_HAPTIC=y` and binds `aw8697_haptic@5a` on `&i2c9`. Other AW8697
boards work if their sysfs path differs via `VIBRATOR_SYSFS`; AW869x or
Qualcomm `qcom-hv-haptics` kernels need a different motor backend.

The AIDL interfaces are VINTF-stable. The OPlus extension is vendor-specific and
does not replace the framework's normal `IVibrator/default` service.

## License

The project is licensed under the MIT License. See `LICENSE`.

The Android vibrator AIDL definitions retain their original AOSP Apache-2.0
copyright headers.
