//! Stands in for the shader compiler of the Windows SDK, on computers without that: it asks the same compiler that is part of Windows.
//! It understands what the build script of GPUI says: `/T target /E entry /Fh header /Vn name /O3 source`.
use std::fmt::Write;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompileFromFile};
use windows::Win32::Graphics::Direct3D::{ID3DBlob, ID3DInclude};
use windows::core::{HSTRING, PCSTR};

fn bytes(b: &ID3DBlob) -> &[u8] {
    // SAFETY: the blob owns that many bytes for as long as it lives.
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer().cast(), b.GetBufferSize()) }
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| panic!("{k} is missing"));
    let (target, entry, header, name) = (after("/T"), after("/E"), after("/Fh"), after("/Vn"));
    let source = args.last().expect("no source");
    let (entry0, target0) = (format!("{entry}\0"), format!("{target}\0"));
    let (mut code, mut said) = (None, None);
    // The marker 1 stands for the usual way to find included files.
    // SAFETY: all strings end in a zero and live until the call is over; the marker is documented as D3D_COMPILE_STANDARD_FILE_INCLUDE.
    let done = unsafe {
        let include: std::mem::ManuallyDrop<ID3DInclude> = std::mem::transmute(1usize);
        D3DCompileFromFile(&HSTRING::from(source.as_str()), None, &*include, PCSTR(entry0.as_ptr()), PCSTR(target0.as_ptr()), D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut code, Some(&mut said))
    };
    if let Some(s) = &said {
        eprintln!("{}", String::from_utf8_lossy(bytes(s)));
    }
    let (Ok(()), Some(code)) = (done, code) else { std::process::exit(1) };
    let mut out = format!("const BYTE {name}[] =\n{{\n");
    for line in bytes(&code).chunks(16) {
        for b in line {
            let _ = write!(out, "{b},");
        }
        out.push('\n');
    }
    out.push_str("};\n");
    std::fs::write(header, out).expect("cannot write the header");
}
