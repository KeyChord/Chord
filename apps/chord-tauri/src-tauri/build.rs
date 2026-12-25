fn main() {
    bundle_core_chords();
    // Packages keep prebuilt Node-API modules under `target/<triple>/...`; the `chord`
    // `import.meta.chord.resolveNative` needs the app's triple to pick the right subtree.
    println!(
        "cargo:rustc-env=CHORD_TARGET_TRIPLE={}",
        std::env::var("TARGET").expect("cargo sets TARGET")
    );

    // rbun links `libbun_embed.dylib` dynamically. Development builds (`tauri dev`,
    // `cargo test`, plain `cargo build`) run from `target/` and find it where rbun
    // built or CI downloaded it. `tauri build` ships it in `Contents/Frameworks`
    // (`bundle.macOS.frameworks` in tauri.conf.json), and that binary must not look
    // anywhere else: Chord has library validation off (Entitlements.plist), so a
    // directory outside the bundle on its rpath, such as CI's
    // /Users/runner/work/_temp/bun-embed, would load whatever someone puts there.
    // XProtect refuses to open such an app ("Apple could not verify Chord is free of
    // malware"), notarized or not.
    let macos = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    if macos && tauri_build::is_dev() {
        if let Ok(lib_dir) = std::env::var("DEP_BUN_EMBED_LIB_DIR") {
            // Not `-bins`: the test harness links the library too.
            println!("cargo:rustc-link-arg=-Wl,-rpath,{lib_dir}");
        }
    }
    if macos {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // Older tauri-build only links the Common Controls manifest into app
        // binaries. Windows tests also link Tauri's TaskDialogIndirect import.
        let manifest =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
        tauri_build::try_build(
            tauri_build::Attributes::new()
                .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest()),
        )
        .expect("build Tauri application resources");
    } else {
        tauri_build::build();
    }
}

fn bundle_core_chords() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let relative = "chords/com/leonsilicon/chord/macos.toml";
    let canonical = manifest.join("../../../../chords/@keychord/chords-chord");
    let bundled = manifest.join("../data/chords-chord");
    // Cargo runs this script, and compiles Chord again, on every build while a path it watches is
    // missing. So the sibling `chords` checkout is watched only where there is one. After cloning it
    // beside an already built Chord, touch this file once to switch to its bindings.
    for root in [&canonical, &bundled]
        .into_iter()
        .filter(|root| root.join(relative).is_file())
    {
        println!("cargo:rerun-if-changed={}", root.join(relative).display());
        println!(
            "cargo:rerun-if-changed={}",
            root.join("package.json").display()
        );
    }
    let root = if canonical.join(relative).is_file() {
        canonical
    } else {
        bundled
    };
    let source = root.join(relative);
    let contents = std::fs::read(&source).expect("the core Chord bindings must be bundled");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    std::fs::write(output.join("chords-chord.macos.toml"), contents)
        .expect("write bundled Chord bindings");
    std::fs::copy(
        root.join("package.json"),
        output.join("chords-chord.package.json"),
    )
    .expect("write bundled Chord package manifest");
    println!("cargo:rustc-env=CHORD_CORE_SOURCE={}", source.display());
}
