//! CLI de cook de texturas: `texture_cook <in.raiasset> <out.raiasset> --platform windows|linux`.
//!
//! Transcodifica las texturas de un `.raiasset` a los formatos BC de la
//! plataforma (`rai_engine_core::assets::transcode_raiasset_textures`) para
//! que los scripts de build no dependan solo de la API in-process: el bake
//! del editor ya guarda BC por rol (pasa intacto) y las RGBA8 legadas o
//! <64 px se convierten aquí. La salida es siempre el `<out>` indicado; los
//! scripts de build apuntan a copias en staging/dist, nunca al proyecto.
//!
//! Códigos de salida: `0` ok, `1` error de E/S o de transcodificación,
//! `2` uso incorrecto.

use std::process::ExitCode;

use rai_engine_core::assets::{PlatformTextureProfile, transcode_raiasset_textures};

const USAGE: &str = "uso: texture_cook <in.raiasset> <out.raiasset> --platform windows|linux";

fn parse_platform(value: &str) -> Option<PlatformTextureProfile> {
    match value {
        "windows" => Some(PlatformTextureProfile::WindowsVulkan),
        "linux" => Some(PlatformTextureProfile::LinuxVulkan),
        _ => None,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut positionals: Vec<&str> = Vec::new();
    let mut platform: Option<PlatformTextureProfile> = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--platform" {
            let Some(value) = args.get(i + 1) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            let Some(parsed) = parse_platform(value) else {
                eprintln!("plataforma desconocida: {value} (usa windows|linux)");
                return ExitCode::from(2);
            };
            platform = Some(parsed);
            i += 2;
        } else if let Some(value) = arg.strip_prefix("--platform=") {
            let Some(parsed) = parse_platform(value) else {
                eprintln!("plataforma desconocida: {value} (usa windows|linux)");
                return ExitCode::from(2);
            };
            platform = Some(parsed);
            i += 1;
        } else if arg.starts_with("--") {
            eprintln!("opción desconocida: {arg}\n{USAGE}");
            return ExitCode::from(2);
        } else {
            positionals.push(arg);
            i += 1;
        }
    }
    let (Some(input), Some(output), Some(platform)) =
        (positionals.first(), positionals.get(1), platform)
    else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if positionals.len() != 2 {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }

    let bytes = match std::fs::read(input) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("no se pudo leer {input}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let cooked = match transcode_raiasset_textures(&bytes, platform) {
        Ok(cooked) => cooked,
        Err(error) => {
            eprintln!("no se pudieron cocinar las texturas de {input}: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = std::fs::write(output, &cooked) {
        eprintln!("no se pudo escribir {output}: {error}");
        return ExitCode::FAILURE;
    }
    println!(
        "texturas cocinadas para {}: {input} -> {output}",
        platform.name()
    );
    ExitCode::SUCCESS
}
