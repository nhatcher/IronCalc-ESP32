//! Minimal driver for the ST7565R 128x64 LCD on the Franzis display shield,
//! write-only over SPI, with a frame buffer that embedded-graphics draws into.

use embedded_graphics::{pixelcolor::BinaryColor, prelude::*};
use esp_hal::{delay::Delay, gpio::Output, spi::master::Spi, Blocking};

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 64;
/// First visible RAM column. The controller has 132 columns; change to 4 if
/// the image is shifted or a strip of garbage shows at one edge.
const COLUMN_OFFSET: u8 = 0;
/// Init sequence from the kit's book (chapter 2), contrast 0x18.
const INIT: [u8; 13] = [
    0xA0, 0xC8, 0xA6, 0xA2, 0x2F, 0xF8, 0x00, 0x27, 0x81, 0x18, 0xAC, 0x00, 0x40,
];

pub struct St7565<'d> {
    spi: Spi<'d, Blocking>,
    cs: Output<'d>,
    a0: Output<'d>,
    rst: Output<'d>,
    buffer: [u8; WIDTH * HEIGHT / 8],
}

impl<'d> St7565<'d> {
    pub fn new(spi: Spi<'d, Blocking>, cs: Output<'d>, a0: Output<'d>, rst: Output<'d>) -> Self {
        Self {
            spi,
            cs,
            a0,
            rst,
            buffer: [0; WIDTH * HEIGHT / 8],
        }
    }

    fn send(&mut self, data: bool, bytes: &[u8]) {
        if data {
            self.a0.set_high();
        } else {
            self.a0.set_low();
        }
        self.cs.set_low();
        self.spi.write(bytes).unwrap();
        self.cs.set_high();
    }

    pub fn command(&mut self, bytes: &[u8]) {
        self.send(false, bytes);
    }

    pub fn init(&mut self) {
        let delay = Delay::new();
        self.cs.set_high();
        self.rst.set_low();
        delay.delay_millis(10);
        self.rst.set_high();
        delay.delay_millis(10);
        self.command(&INIT);
        self.flush();
        self.command(&[0xA4, 0xAF]); // normal display, display on
    }

    /// Contrast (electronic volume), 0..=63.
    #[allow(dead_code)]
    pub fn set_contrast(&mut self, value: u8) {
        self.command(&[0x81, value & 0x3F]);
    }

    /// true: every pixel on regardless of RAM (smoke test).
    #[allow(dead_code)]
    pub fn all_pixels_on(&mut self, on: bool) {
        self.command(&[if on { 0xA5 } else { 0xA4 }]);
    }

    pub fn clear_buffer(&mut self) {
        self.buffer.fill(0);
    }

    pub fn flush(&mut self) {
        for page in 0..(HEIGHT / 8) as u8 {
            let col = COLUMN_OFFSET;
            self.command(&[0xB0 | page, 0x10 | (col >> 4), col & 0x0F]);
            let start = page as usize * WIDTH;
            let mut row = [0u8; WIDTH];
            row.copy_from_slice(&self.buffer[start..start + WIDTH]);
            self.send(true, &row);
        }
    }
}

impl OriginDimensions for St7565<'_> {
    fn size(&self) -> Size {
        Size::new(WIDTH as u32, HEIGHT as u32)
    }
}

impl DrawTarget for St7565<'_> {
    type Color = BinaryColor;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(p, color) in pixels {
            if p.x < 0 || p.y < 0 || p.x >= WIDTH as i32 || p.y >= HEIGHT as i32 {
                continue;
            }
            let (x, y) = (p.x as usize, p.y as usize);
            let idx = (y / 8) * WIDTH + x;
            let bit = 1 << (y % 8);
            if color.is_on() {
                self.buffer[idx] |= bit;
            } else {
                self.buffer[idx] &= !bit;
            }
        }
        Ok(())
    }
}
