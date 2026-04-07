#![no_std]
#![no_main]
use cortex_m::prelude::_embedded_hal_blocking_delay_DelayMs;
use defmt::{*, panic};
use embassy_executor::Spawner;
use embassy_time::{Timer, Delay};
use embassy_futures::join::{join3, join4};
use embassy_futures::block_on;
use embassy_stm32::{bind_interrupts};
use embassy_stm32::peripherals::USB_OTG_FS;
use embassy_stm32::time::Hertz;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::usb::{self, Driver, Instance, InterruptHandler};
use embassy_usb::Builder;
use embassy_usb::class::cdc_acm::{CdcAcmClass, State};
use embassy_usb::driver::EndpointError;
use mpu6050::*;
use mpu6050::device::{PWR_MGMT_1, WHOAMI, DEFAULT_SLAVE_ADDR, GyroRange, AccelRange, ACCEL_HPF};
use {defmt_rtt as _, panic_probe as _};


bind_interrupts!(struct Irqs{
    OTG_FS => InterruptHandler<USB_OTG_FS>;
});

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    info!("hello world");
    
    //const TIMER: u64 = 1_000;
    let mut config = embassy_stm32::Config::default();
    {
        use embassy_stm32::rcc::*;
        config.rcc.hse = Some(Hse {
            freq: Hertz(25_000_000),
            mode: HseMode::Oscillator,
        });
        config.rcc.pll_src = PllSource::HSE;
        config.rcc.pll = Some(Pll {
            prediv: PllPreDiv::DIV25,
            mul: PllMul::MUL192,
            divp: Some(PllPDiv::DIV2), // 8mhz / 4 * 168 / 2 = 168Mhz.
            divq: Some(PllQDiv::DIV4), // 8mhz / 4 * 168 / 7 = 48Mhz.
            divr: None,
        });
        config.rcc.ahb_pre = AHBPrescaler::DIV1;
        config.rcc.apb1_pre = APBPrescaler::DIV4; // 96/4 = 24 MHz
        config.rcc.apb2_pre = APBPrescaler::DIV2; // 96/2 = 48 MHz
        config.rcc.mux.clk48sel = mux::Clk48sel::PLL1_Q;
    }
    let p = embassy_stm32::init(config);
    
    let mut led_c13 = Output::new(p.PC13, Level::High, Speed::Low);
    
    let scl = p.PB6;
    let sda = p.PB7;
    let mut i2c_config = i2c::Config::default();
    let mut imu_connection = I2c::new_blocking(
        p.I2C1,
        scl,
        sda,
        i2c_config
    );
    
    // delay to let imu set up
    Delay.delay_ms(100u8);
    let mut imu = Mpu6050::new(imu_connection);
    
    // wake manually (unwrapped .init(&mut delay)) as for some reason passing the delay into init itsself as &mut doesn't work
    imu.write_byte(PWR_MGMT_1::ADDR, 0x01).unwrap();
    Delay.delay_ms(100u8);
    println!("awakened");
    
    let address = imu.read_byte(WHOAMI).unwrap();
    if address != DEFAULT_SLAVE_ADDR {
        panic!("invalid adress");
    }
    // info!("valid");
    
    imu.set_accel_range(AccelRange::G2).unwrap();
    info!("accel set");
    imu.set_gyro_range(GyroRange::D250).unwrap();
    info!("gyro set");
    imu.set_accel_hpf(ACCEL_HPF::_RESET).unwrap();
    info!("hpf reset");

    // Create the driver, from the HAL.
    let mut ep_out_buffer = [0u8; 256];
    let mut config = embassy_stm32::usb::Config::default();

    // Do not enable vbus_detection. This is a safe default that works in all boards.
    // However, if your USB device is self-powered (can stay powered on if USB is unplugged), you need
    // to enable vbus_detection to comply with the USB spec. If you enable it, the board
    // has to support it or USB won't work at all. See docs on `vbus_detection` for details.
    config.vbus_detection = false;

    let driver = Driver::new_fs(p.USB_OTG_FS, Irqs, p.PA12, p.PA11, &mut ep_out_buffer, config);

    // Create embassy-usb Config
    let mut config = embassy_usb::Config::new(0xc0de, 0xcafe);
    config.manufacturer = Some("Embassy");
    config.product = Some("USB-serial example");
    config.serial_number = Some("12345678");

    // Create embassy-usb DeviceBuilder using the driver and config.
    // It needs some buffers for building the descriptors.
    let mut config_descriptor = [0; 256];
    let mut bos_descriptor = [0; 256];
    let mut control_buf = [0; 64];

    let mut state = State::new();

    let mut builder = Builder::new(
        driver,
        config,
        &mut config_descriptor,
        &mut bos_descriptor,
        &mut [], // no msos descriptors
        &mut control_buf,
    );

    // Create classes on the builder.
    let mut class = CdcAcmClass::new(&mut builder, &mut state, 64);

    // Build the builder.
    let mut usb = builder.build();

    // Run the USB device.
    let usb_fut = usb.run();

    // Do stuff with the class!
    let echo_fut = async {
        loop {
            
             
            class.wait_connection().await;
            info!("Connected");
            let _ = echo(&mut class).await;
            info!("Disconnected");
        
            Timer::after_millis(1000).await;
        }
    };
    
    let led_fut = async {
        loop {
            led_c13.set_low();
            Timer::after_millis(1000).await;
            led_c13.set_high();
            Timer::after_millis(1000).await;
        }
    };
    
    let imu_fut = async {
        loop{
            let acc = imu.get_acc_angles().unwrap();
            let temp = imu.get_temp().unwrap();
            info!("angle x: {}, angle y: {}", acc[0], acc[1]);
            info!("temp: {}", temp);
            Timer::after_millis(1000).await;
        } 
    };

    // Run everything concurrently.
    // If we had made everything `'static` above instead, we could do this using separate tasks instead.
    join4(usb_fut, echo_fut, imu_fut, led_fut).await;
}

struct Disconnected {}

impl From<EndpointError> for Disconnected {
    fn from(val: EndpointError) -> Self {
        match val {
            EndpointError::BufferOverflow => panic!("Buffer overflow"),
            EndpointError::Disabled => Disconnected {},
        }
    }
}

async fn echo<'d, T: Instance + 'd>(class: &mut CdcAcmClass<'d, Driver<'d, T>>) -> Result<(), Disconnected> {
    let mut buf = [0; 64];
    loop {
        let n = class.read_packet(&mut buf).await?;
        let data = &buf[..n];
        info!("data: {:x}", data);
        class.write_packet(data).await?;
    }
}

