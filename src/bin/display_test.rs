//! Wiring smoke test for the ST7565R 128x64 display shield.
//!
//! Wiring (see the shield README): SCL=GPIO6, SDA=GPIO7, CS=GPIO18,
//! A0=GPIO19, RST=GPIO20. Run with `cargo run --release --bin display_test`
//! and watch the screen together with the serial output. The test repeats
//! forever. SPI is bit-banged on the same pins.

#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{
    delay::Delay,
    gpio::{Level, Output, OutputConfig},
    main,
};
use esp_println::println;

esp_bootloader_esp_idf::esp_app_desc!();

/// The controller has 132 columns; clear all of them so no stale RAM shows.
const RAM_COLUMNS: usize = 132;
const DEFAULT_CONTRAST: u8 = 0x10;
const DEFAULT_RATIO: u8 = 0x25;

/// SPI is bit-banged slowly (about 50 kHz, mode 0, MSB first) so that the
/// SPI peripheral and its pin routing are out of the picture.
struct Lcd<'d> {
    sck: Output<'d>,
    mosi: Output<'d>,
    cs: Output<'d>,
    a0: Output<'d>,
    rst: Output<'d>,
    delay: Delay,
}

impl Lcd<'_> {
    fn send(&mut self, is_data: bool, bytes: &[u8]) {
        self.a0.set_level(if is_data { Level::High } else { Level::Low });
        self.cs.set_low();
        self.delay.delay_micros(10);
        for &byte in bytes {
            for bit in (0..8).rev() {
                self.mosi
                    .set_level(if byte & (1 << bit) != 0 { Level::High } else { Level::Low });
                self.delay.delay_micros(10);
                self.sck.set_high();
                self.delay.delay_micros(10);
                self.sck.set_low();
            }
        }
        self.delay.delay_micros(10);
        self.cs.set_high();
    }

    fn command(&mut self, bytes: &[u8]) {
        self.send(false, bytes);
    }

    fn data(&mut self, bytes: &[u8]) {
        self.send(true, bytes);
    }

    fn init(&mut self) {
        self.cs.set_high();
        self.rst.set_low();
        self.delay.delay_millis(5);
        self.rst.set_high();
        self.delay.delay_millis(5);
        self.command(&[0xE2]); // software reset
        self.delay.delay_millis(5);
        self.command(&[0xA2, 0xA0, 0xC8, 0x40]); // bias 1/9, ADC normal, COM reverse, start line 0
        for power in [0x2C, 0x2E, 0x2F] {
            self.command(&[power]);
            self.delay.delay_millis(50);
        }
        self.set_contrast(DEFAULT_RATIO, DEFAULT_CONTRAST);
        self.command(&[0xA4, 0xA6, 0xAF]); // normal display, not inverted, display on
    }

    fn set_bias(&mut self, bias: u8) {
        self.command(&[bias]);
    }

    fn set_contrast(&mut self, ratio: u8, volume: u8) {
        self.command(&[ratio, 0x81, volume & 0x3F]);
    }

    /// Write one 8-pixel-high page; `column(c)` gives the byte for RAM column c.
    fn write_page(&mut self, page: u8, column: impl Fn(usize) -> u8) {
        let mut buf = [0u8; RAM_COLUMNS];
        for (c, b) in buf.iter_mut().enumerate() {
            *b = column(c);
        }
        self.command(&[0xB0 | page, 0x10, 0x00]);
        self.data(&buf);
    }

    fn clear(&mut self) {
        for page in 0..8 {
            self.write_page(page, |_| 0);
        }
    }

    /// Border around columns 0..128, a filled 8x8 block in the top-left
    /// corner, an arrow pointing right on the top row and a checkerboard
    /// in the middle.
    fn test_pattern(&mut self) {
        for page in 0..8u8 {
            self.write_page(page, |c| {
                if c >= 128 {
                    return 0;
                }
                if c == 0 || c == 127 {
                    return 0xFF;
                }
                let mut b = 0u8;
                if page == 0 {
                    b |= 0x01; // top edge
                }
                if page == 7 {
                    b |= 0x80; // bottom edge
                }
                if page == 0 && c < 8 {
                    b = 0xFF; // corner marker: top-left
                }
                if page == 0 && (16..40).contains(&c) {
                    // arrow pointing right, rows 3..5 plus a head
                    b |= 0x10;
                    if c >= 36 {
                        b |= 0x0C | 0x20 | 0x40;
                    }
                }
                if (2..6).contains(&page) && (32..96).contains(&c) {
                    b |= if (c / 4) % 2 == 0 { 0x0F } else { 0xF0 };
                }
                b
            });
        }
    }
}

#[main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    let delay = Delay::new();

    let out = OutputConfig::default();
    let mut lcd = Lcd {
        sck: Output::new(p.GPIO6, Level::Low, out),
        mosi: Output::new(p.GPIO7, Level::Low, out),
        cs: Output::new(p.GPIO18, Level::High, out),
        a0: Output::new(p.GPIO19, Level::Low, out),
        rst: Output::new(p.GPIO20, Level::High, out),
        delay,
    };

    println!("ST7565 display test");
    let mut round = 1u32;
    loop {
        println!();
        println!("=== round {} ===", round);
        lcd.init();
        lcd.clear();

        println!("[1] ALL PIXELS ON (0xA5): screen should be fully dark for 3 s");
        lcd.command(&[0xA5]);
        delay.delay_millis(3000);
        lcd.command(&[0xA4]);

        println!("[1b] FULL GRID with all pixels on, 0.75 s per step.");
        println!("     Note the first line where the screen darkens:");
        lcd.command(&[0xA5]);
        for bias in [0xA2u8, 0xA3] {
            for ratio in 0x20..=0x27u8 {
                for volume in [0x10u8, 0x20, 0x30, 0x3F] {
                    println!("     bias 0x{:02X} ratio 0x{:02X} volume 0x{:02X}", bias, ratio, volume);
                    lcd.set_bias(bias);
                    lcd.set_contrast(ratio, volume);
                    delay.delay_millis(750);
                }
            }
        }
        lcd.set_bias(0xA2);
        lcd.set_contrast(DEFAULT_RATIO, DEFAULT_CONTRAST);
        lcd.command(&[0xA4]);

        println!("[2] INVERT ON/OFF: blank screen flashes dark 3 times");
        for _ in 0..3 {
            lcd.command(&[0xA7]);
            delay.delay_millis(400);
            lcd.command(&[0xA6]);
            delay.delay_millis(400);
        }

        println!("[3] TEST PATTERN for 6 s: border on all 4 edges, solid block top-left,");
        println!("    arrow on the top row pointing right, checkerboard in the middle");
        lcd.test_pattern();
        delay.delay_millis(6000);

        println!("[4] CONTRAST SWEEP (ratio 0x{:02X}), 1 s per step:", DEFAULT_RATIO);
        for volume in (0..=0x3F).step_by(4) {
            println!("    volume 0x{:02X}", volume);
            lcd.set_contrast(DEFAULT_RATIO, volume);
            delay.delay_millis(1000);
        }

        println!("[5] RATIO SWEEP (volume 0x{:02X}), 1.5 s per step:", DEFAULT_CONTRAST);
        for ratio in 0x20..=0x27 {
            println!("    ratio 0x{:02X}", ratio);
            lcd.set_contrast(ratio, DEFAULT_CONTRAST);
            delay.delay_millis(1500);
        }
        lcd.set_contrast(DEFAULT_RATIO, DEFAULT_CONTRAST);

        println!("round done, restarting in 3 s");
        delay.delay_millis(3000);
        round += 1;
    }
}
