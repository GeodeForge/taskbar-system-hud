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

/// Turns an .ico file into a .res file, which the linker places in the program as its icon.
fn resources(ico: &[u8]) -> Vec<u8> {
    const ICON: u16 = 3;
    const ICON_GROUP: u16 = 14;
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
    file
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
