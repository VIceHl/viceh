//! How the new program is started. It takes no arguments: what it is told is in
//! the environment and in the player's settings file. Only names it reads are set
//! here, which `tests/program-reads.test.mjs` checks against its source.
use super::*;

pub(super) fn command(ctx: &LaunchContext, config: &Config, root: &Path, write: bool, display: Option<(u32, u32)>) -> Result<Command> {
    let (paths, launch) = (&config.paths, &config.launch);
    let mut child = ctx.child(config, root, Kind::Play);
    child
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    config::validate_path("gameDir", &paths.game_dir)?;
    config::validate_path("cacheDir", &paths.cache_dir)?;
    let data = config::data_dir(&paths.data_dir)?;
    child
        .env("LARP_LOG", "info")
        .env("NO_COLOR", "1")
        .env("LARP_GAME_DIR", &paths.game_dir)
        .env("LARP_CACHE_DIR", &paths.cache_dir)
        .env("LARP_DATA_DIR", data)
        .env("LARP_OVERLAY_THEME", overlay_theme_env(&config.theme));
    if let Some(bindings) = bindings_file(ctx, paths, root, write)? {
        child.env("LARP_MNK_BINDINGS", bindings);
    }
    // Without the name it looks beside itself.
    let earlier = paths.larp_exe.parent().unwrap_or(root);
    if let Some(dir) = [root, earlier]
        .into_iter()
        .find_map(|from| resolve_runtime_dir(from, &paths.game_dir, "fsr", "amd_fidelityfx_loader_dx12.dll"))
    {
        child.env("LARP_FSR_PATH", dir);
    }
    // Left alone, the engine takes the console's own size, whatever the screen is.
    let resolution = match launch.resolution.as_str() {
        DEFAULT => crate::hardware::new_program_resolution(display),
        chosen => chosen.to_owned(),
    };
    child.env("LARP_RESOLUTION", resolution);
    if launch.disable_native_mods {
        child.env(NATIVE_MODS_OVERRIDE, "1");
    } else if let Ok(Some(dir)) = crate::mods::extra_dir(config) {
        child.env("LARP_MODS_DIR", dir);
    }
    if launch.large_pages {
        child.env("VICEH_LARGE_PAGES", "on");
    }
    child.env("LARP_RAIN_FIX", if launch.rain_fix { "1" } else { "0" });
    if launch.ds_input == PlayStationInput::Native {
        child.env("LARP_DUALSENSE", "native");
    }
    shared_options(&mut child, launch);
    let user_details = std::env::var_os(gpu_details::SWITCH);
    gpu_details::apply_full(&mut child, launch, user_details.as_deref());
    Ok(child)
}
