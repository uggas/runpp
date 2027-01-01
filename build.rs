fn main() {
    #[cfg(windows)]
    {
        let ico_path = std::path::Path::new(r#"assets\runpp.ico"#);
        if !ico_path.exists() {
            let _ = std::fs::create_dir_all(r#"assets"#);
            write_default_ico(ico_path);
        }
        let mut res = winresource::WindowsResource::new();
        res.set_icon(r#"assets\runpp.ico"#);
        res.set(r#"ProductName"#, r#"Run++"#);
        res.set(r#"FileDescription"#, r#"Run++ Quick Launcher"#);
        res.compile()
            .expect(r#"Failed to compile Windows icon resource"#);
    }
}

#[cfg(windows)]
fn write_default_ico(path: &std::path::Path) {
    let size = 32usize;
    let mut bgra = vec![0u8; size * size * 4];
    let set_px = |buf: &mut [u8], x: usize, y: usize, r: u8, g: u8, b: u8, a: u8| {
        if x < size && y < size {
            let row = size - 1 - y;
            let idx = (row * size + x) * 4;
            buf[idx] = b;
            buf[idx + 1] = g;
            buf[idx + 2] = r;
            buf[idx + 3] = a;
        }
    };
    for y in 0..size {
        for x in 0..size {
            let corner = (x < 4 && y < 4 && x + y < 4)
                || (x >= size - 4 && y < 4 && (size - 1 - x) + y < 4)
                || (x < 4 && y >= size - 4 && x + (size - 1 - y) < 4)
                || (x >= size - 4 && y >= size - 4 && (size - 1 - x) + (size - 1 - y) < 4);
            if !corner {
                set_px(&mut bgra, x, y, 0, 120, 215, 255);
            }
        }
    }
    for i in 0..7 {
        for t in 0..3 {
            set_px(&mut bgra, 6 + i + t, 9 + i, 255, 255, 255, 255);
            set_px(&mut bgra, 6 + i + t, 21 - i, 255, 255, 255, 255);
        }
    }
    for d in 0..7 {
        set_px(&mut bgra, 20 + d, 15, 255, 110, 64, 255);
        set_px(&mut bgra, 20 + d, 16, 255, 110, 64, 255);
        set_px(&mut bgra, 23, 12 + d, 255, 110, 64, 255);
        set_px(&mut bgra, 24, 12 + d, 255, 110, 64, 255);
    }
    let and_mask = vec![0u8; (size / 8) * size];
    let dib_size = 40u32 + bgra.len() as u32 + and_mask.len() as u32;
    let mut ico = Vec::with_capacity(22 + dib_size as usize);
    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    ico.extend_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
    ico.extend_from_slice(&dib_size.to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(&40u32.to_le_bytes());
    ico.extend_from_slice(&(size as i32).to_le_bytes());
    ico.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&32u16.to_le_bytes());
    ico.extend_from_slice(&[0u8; 24]);
    ico.extend_from_slice(&bgra);
    ico.extend_from_slice(&and_mask);
    let _ = std::fs::write(path, ico);
}
