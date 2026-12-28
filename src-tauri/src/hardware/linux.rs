//! What Linux says of the graphics card and the power it runs on: the card
//! from sysfs and, for a card whose driver keeps its memory out of sysfs,
//! from the maker's own tool; the power from the supplies and firmware
//! profile the kernel lists.

use super::{GpuInfo, Power};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Where the kernel lists the cards, as `card0`, `card1`, and the connectors
/// beside them as `card0-HDMI-A-1`.
const DRM: &str = "/sys/class/drm";
/// Where the kernel lists the power supplies, as `AC` and `BAT0`.
const POWER_SUPPLY: &str = "/sys/class/power_supply";
/// The profile the firmware of many laptops offers, `low-power` while the PC
/// saves power as Windows' battery saver does.
const PLATFORM_PROFILE: &str = "/sys/firmware/acpi/platform_profile";
/// NVIDIA's PCI vendor id.
const NVIDIA: u32 = 0x10de;

/// The card with the most memory of its own, as `best_adapter` picks it on
/// Windows. A card with no memory of its own listed counts as 0, as an
/// integrated card does. `None` when there is no card it can name: no card,
/// a card whose vendor id can't be read, or an NVIDIA card nvidia-smi
/// doesn't list.
pub fn detect_gpu() -> Option<GpuInfo> {
    let mut best: Option<GpuInfo> = None;
    for card in cards(Path::new(DRM)) {
        let Some(gpu) = card_gpu(&card.join("device"), pci_ids()) else {
            continue;
        };
        if best
            .as_ref()
            .is_none_or(|had| gpu.dedicated_memory_bytes > had.dedicated_memory_bytes)
        {
            best = Some(gpu);
        }
    }
    best
}

/// Whether the graphics card has no memory of its own and shares the
/// processor's. The card `detect_gpu` picks says: one that lists no memory of
/// its own shares it, as Intel's integrated cards do. AMD's APUs list part of
/// the system's memory as their own, so they count as having some.
pub fn shares_memory() -> Option<bool> {
    Some(detect_gpu()?.dedicated_memory_bytes == 0)
}

/// Whether the PC runs on battery and saves power. On battery while a battery
/// says it is discharging and no mains supply says it is feeding the PC.
pub fn power() -> Power {
    power_from(Path::new(POWER_SUPPLY), Path::new(PLATFORM_PROFILE))
}

/// The same, from the two places the kernel keeps it, so a test can give it
/// its own.
fn power_from(supplies: &Path, profile: &Path) -> Power {
    let mut mains_online = false;
    let mut discharging = false;
    if let Ok(entries) = std::fs::read_dir(supplies) {
        for entry in entries.flatten() {
            let dir = entry.path();
            let kind = std::fs::read_to_string(dir.join("type")).unwrap_or_default();
            match kind.trim() {
                "Mains" | "USB" | "Wireless" => {
                    // `online` is 1 while the supply feeds the PC.
                    let online = std::fs::read_to_string(dir.join("online"))
                        .is_ok_and(|value| value.trim() == "1");
                    mains_online |= online;
                }
                "Battery" => {
                    let status = std::fs::read_to_string(dir.join("status")).unwrap_or_default();
                    discharging |= status.trim() == "Discharging";
                }
                _ => {}
            }
        }
    }
    let saving = std::fs::read_to_string(profile).is_ok_and(|value| value.trim() == "low-power");
    Power { on_battery: discharging && !mains_online, saving }
}

/// The DRM cards, as `card0` and `card1`. Connectors sit beside them as
/// `card0-HDMI-A-1` and `version` is a file, neither of them a card.
fn cards(drm: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(drm) else {
        return Vec::new();
    };
    let mut cards: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.strip_prefix("card")
                .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
        })
        .map(|entry| entry.path())
        .collect();
    cards.sort();
    cards
}

/// One card: its maker's and device's PCI ids, its name and the memory of its
/// own. `None` when its maker's id can't be read.
fn card_gpu(device: &Path, ids: &PciIds) -> Option<GpuInfo> {
    let vendor_id = read_hex(&device.join("vendor"))?;
    let device_id = read_hex(&device.join("device")).unwrap_or(0);
    let (name, dedicated_memory_bytes) = match read_bytes(&device.join("mem_info_vram_total")) {
        // amdgpu and nouveau list the card's own memory here, and so does
        // Intel's driver on a card that has some.
        Some(bytes) => (card_name(ids, vendor_id, device_id), bytes),
        // NVIDIA's driver keeps the card's memory out of sysfs; nvidia-smi
        // knows it, and only this path starts it.
        None if vendor_id == NVIDIA => {
            let bus = bus_of(device)?;
            let card = nvidia_cards().iter().find(|card| same_bus(&card.bus, &bus))?.clone();
            (card.name, card.memory_bytes)
        }
        // No memory listed: an integrated card, which shares the processor's.
        None => (card_name(ids, vendor_id, device_id), 0),
    };
    Some(GpuInfo { name, vendor_id, dedicated_memory_bytes })
}

/// The PCI bus the card sits on, "0000:01:00.0", as the kernel's uevent
/// names it.
fn bus_of(device: &Path) -> Option<String> {
    let uevent = std::fs::read_to_string(device.join("uevent")).ok()?;
    let bus = uevent.lines().find_map(|line| line.strip_prefix("PCI_SLOT_NAME="))?;
    Some(bus.trim().to_string())
}

/// The card's name, from its ids: the maker's name and the list's name for
/// the device, or the ids themselves when the list isn't installed.
fn card_name(ids: &PciIds, vendor_id: u32, device_id: u32) -> String {
    match ids.device(vendor_id, device_id) {
        Some(name) => format!("{} {name}", maker(vendor_id)),
        None => format!("{} GPU ({vendor_id:04x}:{device_id:04x})", maker(vendor_id)),
    }
}

/// The maker's short name, for the cards the PCI ID list can't name.
fn maker(vendor_id: u32) -> &'static str {
    match vendor_id {
        0x1002 => "AMD",
        NVIDIA => "NVIDIA",
        0x8086 => "Intel",
        _ => "Unknown",
    }
}

/// A number sysfs writes as hex, "0x10de", with the 0x it starts with.
fn read_hex(path: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(path).ok()?;
    u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
}

/// A number sysfs writes as plain digits, in the unit its file's name gives.
fn read_bytes(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// What nvidia-smi says of each NVIDIA card: the bus it is on, its name and
/// the memory it has. Read once, since starting it costs a moment.
fn nvidia_cards() -> &'static [NvidiaCard] {
    static CARDS: OnceLock<Vec<NvidiaCard>> = OnceLock::new();
    CARDS.get_or_init(|| {
        let Ok(output) = std::process::Command::new("nvidia-smi")
            .args([
                "--query-gpu=pci.bus_id,name,memory.total",
                "--format=csv,noheader,nounits",
            ])
            .output()
        else {
            crate::omoio_log::line("Graphics card: nvidia-smi could not be started");
            return Vec::new();
        };
        if !output.status.success() {
            crate::omoio_log::line("Graphics card: nvidia-smi failed");
            return Vec::new();
        }
        String::from_utf8_lossy(&output.stdout).lines().filter_map(nvidia_card).collect()
    })
}

/// One card as nvidia-smi writes it: "00000000:01:00.0, NVIDIA GeForce RTX
/// 3070, 8192", the memory in MiB. A card name never has a comma in it.
#[derive(Clone, Debug, PartialEq)]
struct NvidiaCard {
    bus: String,
    name: String,
    memory_bytes: u64,
}

fn nvidia_card(line: &str) -> Option<NvidiaCard> {
    let mut parts = line.split(',').map(str::trim);
    let bus = parts.next()?;
    let name = parts.next()?;
    let memory_bytes = parts.next()?.parse::<u64>().ok()? << 20;
    if bus.is_empty() || name.is_empty() {
        return None;
    }
    Some(NvidiaCard {
        bus: bus.to_string(),
        name: name.to_string(),
        memory_bytes,
    })
}

/// Whether two names of a PCI bus are the same bus: sysfs writes the domain
/// with four digits and nvidia-smi with eight, "0000:01:00.0" and
/// "00000000:01:00.0".
fn same_bus(a: &str, b: &str) -> bool {
    fn split(bus: &str) -> Option<(u32, String)> {
        let (domain, rest) = bus.split_once(':')?;
        Some((u32::from_str_radix(domain, 16).ok()?, rest.to_ascii_lowercase()))
    }
    match (split(a), split(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// The PCI ID list from hwdata, which names each card by its maker's and
/// device's ids, read once into a map.
struct PciIds(Option<HashMap<(u32, u32), String>>);

impl PciIds {
    /// The places distributions install the list. Some keep it gzipped.
    fn read() -> Self {
        const PLACES: [&str; 3] = [
            "/usr/share/hwdata/pci.ids",
            "/usr/share/misc/pci.ids",
            "/usr/share/misc/pci.ids.gz",
        ];
        for place in PLACES {
            if let Ok(text) = read_pci_ids(Path::new(place)) {
                return PciIds::parse(&text);
            }
        }
        PciIds(None)
    }

    /// The list's device names by their maker's and device's ids, taking the
    /// first line of each device under its maker.
    fn parse(text: &str) -> Self {
        let mut names = HashMap::new();
        let mut vendor: Option<u32> = None;
        for line in text.lines() {
            if !line.starts_with('\t') {
                // A comment, which the list puts inside a maker's lines too
                // ("# nee ATI Technologies, Inc."), names no maker and ends none.
                if line.starts_with('#') {
                    continue;
                }
                // A maker's line at the left edge, a class's ("C 00  ...") or
                // a blank one. Only a maker's line has four hex digits and two
                // spaces after them.
                vendor = line.split_once("  ").and_then(|(id, _)| {
                    if id.len() == 4 && id.chars().all(|c| c.is_ascii_hexdigit()) {
                        u32::from_str_radix(id, 16).ok()
                    } else {
                        None
                    }
                });
                continue;
            }
            let Some(vendor_id) = vendor else {
                continue;
            };
            if line.starts_with("\t\t") {
                continue;
            }
            if let Some((id, name)) = line.trim_start().split_once("  ") {
                if id.len() == 4 && id.chars().all(|c| c.is_ascii_hexdigit()) {
                    if let Ok(device_id) = u32::from_str_radix(id, 16) {
                        names
                            .entry((vendor_id, device_id))
                            .or_insert_with(|| name.trim().to_string());
                    }
                }
            }
        }
        PciIds(Some(names))
    }

    /// The card's name: its line under its maker's in the list, "Navi 31
    /// [Radeon RX 7900 XT/XTX]" under "1002  Advanced Micro Devices".
    fn device(&self, vendor_id: u32, device_id: u32) -> Option<String> {
        self.0.as_ref()?.get(&(vendor_id, device_id)).cloned()
    }
}

fn pci_ids() -> &'static PciIds {
    static IDS: OnceLock<PciIds> = OnceLock::new();
    IDS.get_or_init(PciIds::read)
}

fn read_pci_ids(path: &Path) -> std::io::Result<String> {
    if path.extension().is_some_and(|ext| ext == std::ffi::OsStr::new("gz")) {
        use std::io::Read;
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path)?).read_to_string(&mut text)?;
        Ok(text)
    } else {
        std::fs::read_to_string(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("omoio-linux-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_card_directories_with_a_number_are_cards() {
        let dir = scratch("cards");
        for name in ["card0", "card1", "card0-HDMI-A-1", "cardX", "card"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
        }
        std::fs::write(dir.join("version"), "drm 1.1.0\n").unwrap();
        let found: Vec<String> = cards(&dir)
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(found, ["card0", "card1"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_card_is_named_by_its_makers_and_device_ids() {
        // The shape of pci.ids: a maker's line at the left edge, its devices
        // indented once, their subsystems indented twice, then the classes.
        let ids = PciIds::parse(
            "#\n# List of PCI ID's\n#\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n# nee ATI Technologies, Inc.\n\t744c  Navi 31 [Radeon RX 7900 XT/XTX]\n\t\t1002 744c  Subsystem\n\t731f  Navi 10 [Radeon RX 5600 OEM/5600 XT/5700/5700 XT]\n\n8086  Intel Corporation\n\t9a49  Alder Lake-P GT2 [Iris Xe Graphics]\nC 00  Unclassified device\n\t00  Non-VGA unclassified device\n",
        );
        assert_eq!(ids.device(0x1002, 0x744c).as_deref(), Some("Navi 31 [Radeon RX 7900 XT/XTX]"));
        assert_eq!(
            ids.device(0x1002, 0x731f).as_deref(),
            Some("Navi 10 [Radeon RX 5600 OEM/5600 XT/5700/5700 XT]"),
            "after a comment inside the maker's lines"
        );
        assert_eq!(ids.device(0x8086, 0x9a49).as_deref(), Some("Alder Lake-P GT2 [Iris Xe Graphics]"));
        assert_eq!(ids.device(0x1002, 0x9a49), None, "the same device id under another maker");
        assert_eq!(ids.device(0x10de, 0x2206), None, "a maker the list doesn't have");
        assert_eq!(PciIds(None).device(0x1002, 0x744c), None, "no list installed");
    }

    #[test]
    fn a_card_is_read_from_its_sysfs_files() {
        let device = scratch("card").join("device");
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("vendor"), "0x1002\n").unwrap();
        std::fs::write(device.join("device"), "0x744c\n").unwrap();
        std::fs::write(device.join("mem_info_vram_total"), "17163091968\n").unwrap();
        let ids = PciIds::parse("1002  Advanced Micro Devices\n\t744c  Navi 31 [Radeon RX 7900 XT/XTX]\n");
        let gpu = card_gpu(&device, &ids).unwrap();
        assert_eq!(gpu.vendor_id, 0x1002);
        assert_eq!(gpu.dedicated_memory_bytes, 17163091968);
        assert_eq!(gpu.name, "AMD Navi 31 [Radeon RX 7900 XT/XTX]");

        // An integrated card lists no memory of its own.
        std::fs::remove_file(device.join("mem_info_vram_total")).unwrap();
        assert_eq!(card_gpu(&device, &ids).unwrap().dedicated_memory_bytes, 0);
        assert_eq!(card_gpu(&device, &PciIds(None)).unwrap().name, "AMD GPU (1002:744c)");
        std::fs::remove_dir_all(device.parent().unwrap()).ok();
    }

    #[test]
    fn nvidia_smi_lines_are_read_in_mib() {
        let card = nvidia_card("00000000:01:00.0, NVIDIA GeForce RTX 3070, 8192").unwrap();
        assert_eq!(
            card,
            NvidiaCard {
                bus: "00000000:01:00.0".to_string(),
                name: "NVIDIA GeForce RTX 3070".to_string(),
                memory_bytes: 8192 << 20,
            }
        );
        assert_eq!(nvidia_card("No devices were found"), None);
        assert_eq!(nvidia_card("00000000:01:00.0, NVIDIA GeForce RTX 3070, [N/A]"), None);
    }

    #[test]
    fn the_two_ways_of_writing_a_bus_id_name_the_same_bus() {
        assert!(same_bus("0000:01:00.0", "00000000:01:00.0"));
        assert!(same_bus("0000:0A:00.0", "00000000:0a:00.0"));
        assert!(!same_bus("0000:01:00.0", "00000000:02:00.0"));
        assert!(!same_bus("0000:01:00.1", "0000:01:00.0"));
        assert!(!same_bus("not a bus", "0000:01:00.0"));
    }

    fn supply(root: &Path, name: &str, kind: &str, file: Option<(&str, &str)>) {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("type"), format!("{kind}\n")).unwrap();
        if let Some((key, value)) = file {
            std::fs::write(dir.join(key), format!("{value}\n")).unwrap();
        }
    }

    #[test]
    fn a_laptop_is_on_battery_while_a_battery_discharges_and_no_mains_feeds_it() {
        let root = scratch("power");
        let profile = root.join("platform_profile");
        std::fs::write(&profile, "low-power\n").unwrap();
        supply(&root, "AC", "Mains", Some(("online", "0")));
        supply(&root, "BAT0", "Battery", Some(("status", "Discharging")));
        assert_eq!(power_from(&root, &profile), Power { on_battery: true, saving: true });

        supply(&root, "AC", "Mains", Some(("online", "1")));
        assert_eq!(
            power_from(&root, &profile),
            Power { on_battery: false, saving: true },
            "plugged in"
        );

        std::fs::write(&profile, "balanced\n").unwrap();
        supply(&root, "AC", "Mains", Some(("online", "0")));
        supply(&root, "BAT0", "Battery", Some(("status", "Charging")));
        assert_eq!(
            power_from(&root, &profile),
            Power::default(),
            "the battery isn't discharging"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_desktop_with_no_batteries_is_not_on_battery() {
        let root = scratch("desktop");
        assert_eq!(power_from(&root, &root.join("none")), Power::default());
        std::fs::remove_dir_all(&root).ok();
    }
}
