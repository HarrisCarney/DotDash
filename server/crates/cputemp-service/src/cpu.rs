use std::arch::x86_64::__cpuid;

/// Everything that is ever read through the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Register {
    /// Intel's IA32_TEMPERATURE_TARGET
    IntelTarget,
    /// Intel's IA32_PACKAGE_THERM_STATUS
    IntelPackage,
    /// AMD's THM_TCON_CUR_TMP
    AmdCurrent,
}

pub trait Driver {
    fn read(&mut self, register: Register) -> Option<u64>;
}

/// A processor whose temperature can be read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cpu {
    Intel,
    /// The first Ryzens report more than they are, by this many degrees.
    Amd { above: f32 },
}

impl Cpu {
    pub fn detect() -> Option<Self> {
        let text = |registers: &[u32]| {
            let bytes: Vec<u8> = registers.iter().flat_map(|r| r.to_le_bytes()).take_while(|b| *b != 0).collect();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let first = __cpuid(0);
        let version = __cpuid(1).eax;
        let family = match version >> 8 & 0xf {
            0xf => 0xf + (version >> 20 & 0xff),
            base => base,
        };
        let package_sensor = first.eax >= 6 && __cpuid(6).eax & 1 << 6 != 0;
        let name = if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
            let part = |leaf| { let r = __cpuid(leaf); [r.eax, r.ebx, r.ecx, r.edx] };
            text(&[part(0x8000_0002), part(0x8000_0003), part(0x8000_0004)].concat())
        } else {
            String::new()
        };
        Self::identify(&text(&[first.ebx, first.edx, first.ecx]), family, package_sensor, &name)
    }

    fn identify(vendor: &str, family: u32, package_sensor: bool, name: &str) -> Option<Self> {
        match vendor {
            "GenuineIntel" if package_sensor => Some(Self::Intel),
            "AuthenticAMD" if (0x17..=0x1a).contains(&family) => {
                // The same list as Linux's k10temp and LibreHardwareMonitor.
                let has = |models: &[&str]| family == 0x17 && models.iter().any(|m| name.contains(m));
                let above = if has(&["Threadripper 19", "Threadripper 29"]) {
                    27.0
                } else if has(&["1600X", "1700X", "1800X"]) {
                    20.0
                } else if has(&["2700X"]) {
                    10.0
                } else {
                    0.0
                };
                Some(Self::Amd { above })
            }
            _ => None,
        }
    }

    /// Degrees Celsius of the whole processor.
    pub fn temperature(self, driver: &mut impl Driver) -> Option<f32> {
        let degrees = match self {
            Self::Intel => {
                let status = driver.read(Register::IntelPackage)?;
                let valid = status & 1 << 31 != 0;
                let below = (status >> 16 & 0x7f) as f32;
                let limit = (driver.read(Register::IntelTarget)? >> 16 & 0xff) as f32;
                (valid && limit > 0.0).then_some(limit - below)?
            }
            Self::Amd { above } => {
                let current = driver.read(Register::AmdCurrent)?;
                // Two ways of saying that the scale starts at -49 instead of 0.
                let shifted = current & 1 << 19 != 0 || current >> 16 & 3 == 3;
                (current >> 21 & 0x7ff) as f32 * 0.125 - if shifted { 49.0 } else { 0.0 } - above
            }
        };
        // A register that could not be read comes back as all zeros or all ones.
        (1.0..=125.0).contains(&degrees).then_some(degrees)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(u64, u64);
    impl Driver for Fake {
        fn read(&mut self, register: Register) -> Option<u64> {
            Some(if register == Register::IntelTarget { self.1 } else { self.0 })
        }
    }

    #[test]
    fn intel() {
        let read = |status, target| Cpu::Intel.temperature(&mut Fake(status, target));
        // 100 degrees at most, and 62 below that. The other bits are flags.
        assert_eq!(read(0x883e_0800, 0x0064_0000), Some(38.0));
        assert_eq!(read(0x8800_0003, 0x0064_0000), Some(100.0));
        // An offset the PC's maker set does not move the scale.
        assert_eq!(read(0x8832_0000, 0x0a69_1400), Some(55.0));
        assert_eq!(read(0x083e_0000, 0x0064_0000), None, "not valid");
        assert_eq!(read(0x883e_0000, 0), None, "no limit");
        assert_eq!(read(0, 0), None);
        assert_eq!(read(u64::MAX, 0x0064_0000), None);
    }

    #[test]
    fn amd() {
        let read = |above, value| Cpu::Amd { above }.temperature(&mut Fake(value, 0));
        let raw = |eighths: u64| eighths << 21;
        assert_eq!(read(0.0, raw(45 * 8 + 1)), Some(45.125));
        assert_eq!(read(0.0, raw((45 + 49) * 8) | 1 << 19), Some(45.0));
        assert_eq!(read(0.0, raw((45 + 49) * 8) | 3 << 16), Some(45.0));
        assert_eq!(read(0.0, raw(45 * 8) | 1 << 16), Some(45.0), "one of the two bits means nothing");
        assert_eq!(read(20.0, raw(65 * 8)), Some(45.0));
        assert_eq!(read(0.0, 0), None);
        assert_eq!(read(0.0, 0xffff_ffff), None);
    }

    #[test]
    fn processors() {
        let amd = |family, name| Cpu::identify("AuthenticAMD", family, false, name);
        assert_eq!(Cpu::identify("GenuineIntel", 6, true, ""), Some(Cpu::Intel));
        assert_eq!(Cpu::identify("GenuineIntel", 6, false, ""), None);
        assert_eq!(Cpu::identify("HygonGenuine", 0x18, true, ""), None);
        assert_eq!(amd(0x15, "AMD FX-8350"), None);
        assert_eq!(amd(0x1b, ""), None);
        assert_eq!(amd(0x17, "AMD Ryzen 7 1800X Eight-Core Processor"), Some(Cpu::Amd { above: 20.0 }));
        assert_eq!(amd(0x17, "AMD Ryzen 7 2700X Eight-Core Processor"), Some(Cpu::Amd { above: 10.0 }));
        assert_eq!(amd(0x17, "AMD Ryzen Threadripper 2950X 16-Core"), Some(Cpu::Amd { above: 27.0 }));
        assert_eq!(amd(0x19, "AMD Ryzen 7 5800X3D 8-Core Processor"), Some(Cpu::Amd { above: 0.0 }));
    }
}
