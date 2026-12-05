# IronCalc on an ESP32-C6

Bare-metal firmware that runs the [IronCalc](https://github.com/ironcalc/IronCalc)
spreadsheet engine on an ESP32-C6 and prints results over USB serial.

There is no operating system and no ESP-IDF: the firmware is built on
[`esp-hal`](https://github.com/esp-rs/esp-hal) and links the `no_std` build of
`ironcalc_base`.

## 1. The chip

| | |
|---|---|
| Chip | ESP32-C6 (QFN40), revision v0.2 |
| Core | RISC-V, single core, 160 MHz (`riscv32imac`) |
| Flash | 4 MB, embedded in the chip |
| RAM | 512 KB, no PSRAM (the C6 cannot take external RAM) |
| Radio | Wi-Fi 6, Bluetooth 5 LE, 802.15.4 (not used here) |

The dev board has two USB-C ports. The exact board model was never identified,
only the chip.

- **Native USB port** (shows up as `303a:1001 Espressif USB JTAG/serial debug unit`):
  the one to use.
- **UART bridge port** (shows up as `1a86:55d3 QinHeng USB Single Serial`): also
  works for flashing.

Both appear as `/dev/ttyACM0` on Linux.

## 2. Setting up a new device

These steps were done on Fedora. Nothing is specific to one board: a second
ESP32-C6 with at least 4 MB of flash needs no changes.

### What to install on the computer

1. **Rust**, through [rustup](https://rustup.rs).
2. **The `esp` Rust toolchain.** This project pins it in `rust-toolchain.toml`.
   It is installed with `espup`:

   ```sh
   cargo install espup
   espup install
   ```

   On the machine this was developed on the toolchain was already present, so
   these two commands were not run as part of this project.
3. **`espflash`**, which uploads the firmware and shows the serial output:

   ```sh
   cargo install espflash
   ```

4. **Access to the serial port.** On Fedora the port belongs to the `dialout`
   group:

   ```sh
   sudo usermod -aG dialout $USER
   ```

   Then log out of the desktop session and back in (or reboot). Until then,
   prefix commands with `sg dialout -c "..."`, for example
   `sg dialout -c "cargo run --release"`.

5. **The two repositories, side by side.** The firmware refers to IronCalc by
   relative path (`../IronCalc/base`):

   ```
   repos/
     IronCalc/     <- on the no-std branch, see section 5
     esp32/        <- this repository
   ```

The first build downloads the `esp-hal` crates. No C toolchain and no ESP-IDF
are needed.

### Uploading to the device

Plug the board in, then:

```sh
cd esp32
cargo run --release
```

This compiles the firmware, flashes it and opens the serial monitor. The first
build takes a couple of minutes, flashing about 20 seconds. Expected output:

```
IronCalc on ESP32-C6
heap: 307200 bytes free of 307200
new_empty: 50 ms, heap used 109608 bytes
evaluate: 31 ms
A1: 21  ->  21
A2: =A1*2  ->  42
A3: =SUM(A1:A2)+SQRT(16)  ->  67
...
```

Press `Ctrl+C` to leave the monitor. The firmware stays in flash and runs again
every time the board is powered.

To check that the board is detected before flashing: `espflash board-info`.

## 3. What workbooks the device can run

### It cannot open an xlsx file

The xlsx importer (the `ironcalc` crate) needs the standard library and is not
part of the firmware. There are two ways to get a workbook onto the device:

- **Build it in code**, as `src/main.rs` does with `Model::new_empty` and
  `set_user_input`.
- **Convert the xlsx on the computer** to IronCalc's binary format and embed
  the result in the firmware:

  ```sh
  cd IronCalc
  cargo run -p ironcalc --bin xlsx_2_icalc -- workbook.xlsx workbook.ic
  ```

  ```rust
  static WORKBOOK: &[u8] = include_bytes!("../workbook.ic");
  let mut model = Model::from_bytes(WORKBOOK, "en")?;
  model.evaluate();
  ```

  Loading a converted `.ic` file with the `no_std` build was checked on the
  computer. It has not been tried on the device yet, and the firmware in this
  repository does not do it.

### Size limits

The whole engine is in the firmware: every function, locale and language. What
limits a workbook is RAM. The firmware has about 364 KB of heap and 114 KB of
stack, and an empty workbook already uses 110 KB of heap.

Measured on the device with `src/bin/limits.rs`, on a sheet ten columns wide:

| Content | Cells that fit | Heap per cell |
|---|---|---|
| Numbers | about 12,000 | about 13 bytes |
| Repeated text (10 distinct values) | about 2,400 | about 88 bytes |
| Unique 12-character text | about 1,200 | about 172 bytes |
| Formulas | about 1,500 | about 98 bytes, plus working memory to evaluate |

- **Formulas:** 1,500 formula cells evaluate (77 ms). At 1,750 the sheet loads
  but evaluation runs out of memory and the chip panics.
- **One formula per row** costs more, about 285 bytes per cell: roughly 960 rows.
- **Long dependency chains** (`A2=A1+1`, `A3=A2+1`, ...) are fine: stack use
  stays flat at about 6 KB.
- **Deeply nested formulas** crash the chip. Each nesting level takes about
  1.8 KB of stack while parsing; 32 levels work, 64 overflow the stack. The
  parser has no depth limit, so the result is a panic, not an error.
- **Mixed workbooks:** these figures are for sheets of one kind of content.
  A real workbook mixes them, and styles, several sheets and defined names
  were not measured.

As a rule of thumb: a workbook with a few hundred formulas and a few thousand
numbers fits; anything that looks like a real business model does not.

### Other differences from the desktop engine

- **Clock:** the board has no real-time clock. `NOW()` and `TODAY()` count from
  power-on, starting at 1 January 1970.
- **Random numbers:** `RAND()` uses a fixed-seed generator, so it gives the
  same sequence after every reset.
- **Floating point:** math functions come from the Rust `libm` crate. Results
  can differ from the desktop build in the last digit.

## 4. Changing the code and uploading again

Edit, then run the same command as the first time:

```sh
cargo run --release
```

It rebuilds only what changed, flashes and opens the monitor. This applies to
changes in this repository and to changes in `../IronCalc/base`.

| File | What it is |
|---|---|
| `src/main.rs` | The demo: creates a workbook, enters formulas, prints results |
| `src/bin/limits.rs` | The measurements of section 3. Run with `cargo run --release --bin limits` (about two minutes, ends in a deliberate crash) |
| `Cargo.toml` | Dependencies; the chip is selected by the `esp32c6` features |
| `.cargo/config.toml` | Target (`riscv32imac-unknown-none-elf`) and the flash command |

Things worth knowing when changing the firmware:

- **Heap size** is `HEAP_SIZE` in `src/main.rs` (300 KB). Whatever RAM the heap
  does not take is the stack, so raising one lowers the other. Creating a
  workbook needs about 51 KB of stack.
- **Evaluation stack budget** is set with `model.set_max_evaluation_stack(...)`
  (16 KB). IronCalc's default of 256 KB is more than the board has.
- **Out of memory** is a panic: the chip prints a backtrace and halts until
  reset.
- **Build only**, without a board attached: `cargo build --release`.

## 5. Which IronCalc branch, and why

Use the **`no-std`** branch of IronCalc (commit `a125326a`, "Add no_std
feature"). At the time of writing it exists only in the local checkout and has
not been pushed to GitHub.

Why not `main`: on `main`, `ironcalc_base` requires the Rust standard library.
On an ESP32 the standard library is only available on top of ESP-IDF,
Espressif's C SDK, which is a download of over a gigabyte and a much heavier
build. Bare-metal `esp-hal`, used here, provides `core` and `alloc` only.

The `no-std` branch adds a `std` feature to `ironcalc_base`, on by default so
nothing changes for other users. This firmware turns it off:

```toml
ironcalc_base = { path = "../IronCalc/base", default-features = false }
```

With `std` off:

- **Collections:** hash maps come from `hashbrown`.
- **Math:** floating-point functions come from `libm`.
- **Clock and random numbers:** supplied by the firmware through
  `ironcalc_base::platform::set_clock` and `set_random`.
- **Clipboard:** the tab-separated text is handled by a small built-in parser
  instead of the `csv` crate.

To check that a change to IronCalc still builds without `std`, from the
IronCalc directory:

```sh
cargo +esp check -p ironcalc_base --no-default-features \
  --target riscv32imac-unknown-none-elf -Zbuild-std=core,alloc
```
