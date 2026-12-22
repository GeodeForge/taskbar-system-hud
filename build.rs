use std::path::PathBuf;

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/hud.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}\\app.manifest");
    let icon = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&icon, resources(&std::fs::read("assets/hud.ico").unwrap())).unwrap();
    println!("cargo:rustc-link-arg-bins={}", icon.display());
}

/// Turns an .ico file into a .res file, which the linker places in the program as its icon, with the program's name
/// and version, which Windows shows under Properties, Details.
fn resources(ico: &[u8]) -> Vec<u8> {
    const ICON: u16 = 3;
    const ICON_GROUP: u16 = 14;
    const VERSION: u16 = 16;
    let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut file = Vec::new();
    add(&mut file, 0, 0, &[]);
    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let entry = 6 + 16 * i as usize;
        let (size, from) = (number(entry + 8), number(entry + 12));
        add(&mut file, ICON, i + 1, &ico[from..from + size]);
        group.extend(&ico[entry..entry + 12]);
        group.extend((i + 1).to_le_bytes());
    }
    add(&mut file, ICON_GROUP, 1, &group);
    add(&mut file, VERSION, 1, &version());
    file
}

/// The version block of a Windows program (VS_VERSIONINFO).
fn version() -> Vec<u8> {
    let text = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts = text.split('.').map(|p| p.parse::<u32>().unwrap());
    let (major, minor, patch) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
    let number = [major << 16 | minor, patch << 16];
    // Signature, layout version, file version, product version, flags mask, flags, Windows NT, a program, no kind, no date.
    let fixed = [0xFEEF04BD, 0x10000, number[0], number[1], number[0], number[1], 0x3F, 0, 0x40004, 1, 0, 0, 0];
    let fixed: Vec<u8> = fixed.iter().flat_map(|n: &u32| n.to_le_bytes()).collect();
    // Windows shows the description when it asks for approval.
    let (title, file) = match std::env::var_os("CARGO_FEATURE_TEMPERATURE") {
        Some(_) => ("Taskbar System HUD temperature", "taskbar-system-hud-temperature.exe"),
        None => ("Taskbar System HUD", "taskbar-system-hud.exe"),
    };
    let names = [
        ("CompanyName", "GeodeForge"),
        ("FileDescription", title),
        ("FileVersion", &text),
        ("InternalName", "taskbar-system-hud"),
        ("LegalCopyright", "Copyright (c) 2026 GeodeForge. MIT licence."),
        ("OriginalFilename", file),
        ("ProductName", "Taskbar System HUD"),
        ("ProductVersion", &text),
    ];
    let texts = names.iter().map(|(name, value)| {
        let wide: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        block(name, 1, wide.len() / 2, &wide, &[])
    });
    // 0409 is US English and 04b0 is Unicode.
    let table = block("040904b0", 1, 0, &[], &texts.collect::<Vec<_>>());
    let language = block("Translation", 0, 4, &[9, 4, 0xB0, 4], &[]);
    let inside = [block("StringFileInfo", 1, 0, &[], &[table]), block("VarFileInfo", 1, 0, &[], &[language])];
    block("VS_VERSION_INFO", 0, fixed.len(), &fixed, &inside)
}

/// One part of the version block: its length, its value's length, whether that is text, its name, its value and the
/// parts inside it, each beginning on a multiple of four.
fn block(name: &str, text: u16, length: usize, value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
    let mut made = vec![0, 0];
    made.extend((length as u16).to_le_bytes());
    made.extend(text.to_le_bytes());
    made.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    for part in std::iter::once(value).chain(inside.iter().map(Vec::as_slice)).filter(|p| !p.is_empty()) {
        made.resize(made.len().next_multiple_of(4), 0);
        made.extend(part);
    }
    let whole = made.len() as u16;
    made[..2].copy_from_slice(&whole.to_le_bytes());
    made
}

fn add(file: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(32u32.to_le_bytes());
    for id in [kind, name] {
        file.extend([0xff, 0xff]);
        file.extend(id.to_le_bytes());
    }
    file.extend([0; 16]);
    file.extend(data);
    file.resize(file.len().next_multiple_of(4), 0);
}
