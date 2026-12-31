import { getLanguage, t } from './i18n'

/** What the program answers while nothing of ours is public. */
export const NOTHING_YET = 'VIceH has no public release yet'

// The native launcher sends these formatted status strings over IPC. Localize
// known messages for display only; the diagnostic log still receives the original.
const formattedMessages: readonly [RegExp, string][] = [
  [/^Prepared, but (\d+) of the game's (\d+) shaders could not be translated\. You can play now\. Something may be missing from the picture$/, "Prepared, but {0} of the game's {1} shaders could not be translated. You can play now. Something may be missing from the picture"],
  [/^Step (\d+) of (\d+): (.+)$/, "Step {0} of {1}: {2}"],
  [/^VIceH cannot use this copy of the game: (.+)\. Check the game folder$/, "VIceH cannot use this copy of the game: {0}. Check the game folder"],
  [/^A file could not be read or written: (.+)\. Check the free space, then prepare again\. It goes on where it stopped$/, "A file could not be read or written: {0}. Check the free space, then prepare again. It goes on where it stopped"],
  [/^These libraries are missing beside hustler\.exe: (.+)\. The launcher gets them under Libraries\.$/, "These libraries are missing beside hustler.exe: {0}. The launcher gets them under Libraries."],
  [/^These files are missing beside hustler\.exe: (.+)\. Unpack the whole VIceH download again\.$/, "These files are missing beside hustler.exe: {0}. Unpack the whole VIceH download again."],
  [/^Windows lacks the Microsoft Visual C\+\+ runtime \(x64\) that the game needs: (.+)\. Install it from (\S+), then prepare again\.$/, "Windows lacks the Microsoft Visual C++ runtime (x64) that the game needs: {0}. Install it from {1}, then prepare again."],
  [/^Preparing failed at step (\d+): (.+)\. Prepare again and it goes on where it stopped$/, "Preparing failed at step {0}: {1}. Prepare again and it goes on where it stopped"],
  [/^Preparing failed: (.+)\. Prepare again and it goes on where it stopped$/, "Preparing failed: {0}. Prepare again and it goes on where it stopped"],
  // What the network or the system says after it goes to the log only.
  [/^Could not reach ([\w.-]+)(?:: .*)?$/s, 'No answer from {0}. Check your connection and try again.'],
  [/^The download did not start(?:: .*)?$/s, 'The download did not start. Check your connection and try again.'],
  [/^The download broke off\. Try again(?:: .*)?$/s, 'The download broke off. Try again.'],
  [/^Launcher (\S+) is already up to date$/, 'Launcher {0} is already up to date.'],
  [/^This version is no longer offered\. Choose another$/, 'This version is no longer offered. Choose another.'],
  [/^The launcher's folder cannot be written to(?:: .*)?$/s, "The launcher's folder cannot be written to. Move it to a folder of your own."],
  [/^Preparing ended early: (.+)\. Prepare again and it goes on where it stopped$/, "Preparing ended early: {0}. Prepare again and it goes on where it stopped"],
  [/The game drive reads only (\d+) MB\/s\. The world can load late while you drive fast\. Use a faster drive if you have one\./, 'The game drive reads only {0} MB/s. The world can load late while you drive fast. Use a faster drive if you have one.'],
  [/Parts of the game read at (\d+) MB\/s, the rest at (\d+) MB\/s\. Copying the game folder anew usually makes old files fast again\./, 'Parts of the game read at {0} MB/s, the rest at {1} MB/s. Copying the game folder anew usually makes old files fast again.'],
  [/The game drive reads about (\d+) MB\/s\./, 'The game drive reads about {0} MB/s.'],
  [/Only (\d+) GB are free for prepared files\. Free at least 20 GB\./, 'Only {0} GB are free for prepared files. Free at least 20 GB.'],
  [/The game is on a hard disk\. The world can load late while you drive fast\. A solid-state drive helps most\./, 'The game is on a hard disk. The world can load late while you drive fast. A solid-state drive helps most.'],
  [/^VIceH could not resolve the import (\S+) \(0xC0000409\)\. See launcher\.log for details\.$/, 'VIceH could not resolve the import {0} (0xC0000409). See launcher.log for details.'],
  [/^containers\s+scanning for shaders \(files scanned: (\d+), unique shaders: (\d+), processed: (\d+)\)$/i, '{0} files scanned · {1} shaders found · {2} processed'],
  [/^This build needs an x86-64-v3 CPU\. Unavailable features: ([A-Z0-9., ]+)\.$/, 'This build needs an x86-64-v3 CPU. Unavailable features: {0}.'],
  [/^Custom, up to (\d+) GB\.$/, 'Custom, up to {0} GB.'],
  [/^Custom and small \(up to (\d+) GB\)\. Shader preparation and the game can crash with 0xC0000005 \/ 0xC0000409 when it runs out\.$/, 'Custom and small (up to {0} GB). Shader preparation and the game can crash with 0xC0000005 / 0xC0000409 when it runs out.'],
  [/^Version ([\d.]+)\. Older than ([\d.]+): update for DLSS 4 \/ Frame Generation and fewer driver resets\.$/, 'Version {0}. Older than {1}: update for DLSS 4 / Frame Generation and fewer driver resets.'],
  [/^Version ([\d.]+)\.$/, 'Version {0}.'],
  [/^Matches the recommendation for (\d+) GB: (.+)\.$/, 'Matches the recommendation for {0} GB: {1}.'],
  [/^Recommended for (\d+) GB: (.+)\.$/, 'Recommended for {0} GB: {1}.'],
  [/^Missing: (.+)\. Re-copy your game dump\.$/, 'Missing: {0}. Re-copy your game dump.'],
  [/^(.+) running: it can swap triggers and bumpers or send each button twice\. Close it while playing \(VIceH reads Xbox, PlayStation and most pads directly\)\.$/, '{0} running: it can swap triggers and bumpers or send each button twice. Close it while playing (VIceH reads Xbox, PlayStation and most pads directly).'],
  [/^(.+) running: its overlay can crash Frame Generation or cost frames\. Close it if you have problems\.$/, '{0} running: its overlay can crash Frame Generation or cost frames. Close it if you have problems.'],
  [/\b(\d+) GB RAM: 16 GB or more is needed; keep the pagefile System Managed and close other apps\./, '{0} GB RAM: 16 GB or more is needed; keep the pagefile System Managed and close other apps.'],
  [/\b(\d+) GB RAM\./, '{0} GB RAM.'],
  [/Only (\d+) GB free on the shader cache drive: keep at least 20 GB free\.$/, 'Only {0} GB free on the shader cache drive: keep at least 20 GB free.'],
  [/\b(\d+) GB free on the shader cache drive\.$/, '{0} GB free on the shader cache drive.'],
  [/^Memory channels: (\d+) modules in (\d+) channels\.$/, 'Memory channels: {0} modules in {1} channels.'],
  [/^Firmware reports (\d+) modules on channel ([A-D0-9])\. Check the motherboard manual for dual-channel slot placement\.$/, 'Firmware reports {0} modules on channel {1}. Check the motherboard manual for dual-channel slot placement.'],
  [/^Fetching checksums for v([^\s]+)…$/, 'Fetching checksums for v{0}…'],
  [/^Downloading launcher v([^\s]+)…$/, 'Downloading launcher v{0}…'],
  [/^Downloading VIceH ([^\s:]+)…$/, 'Downloading VIceH {0}…'],
  [/^Installing launcher v([^\s]+)…$/, 'Installing launcher v{0}…'],
  // As `updater.rs` sends it: an ASCII hyphen and three dots.
  [/^Installed v([^\s]+) - restarting VIceH\.\.\.$/, 'Updated to v{0} — restarting VIceH…'],
  [/^Verifying (.+)$/, 'Verifying {0}'],
  [/^System managed, but only ([\d.]+) GB free on (.+?) — Windows needs ~20 GB free to grow the pagefile or the game can crash with os error 1455\.$/, "System managed, but only {0} GB free on {1} — Windows needs ~20 GB free to grow the pagefile or the game can crash with os error 1455."],
  [/^Custom and small \(up to (\d+) GB; commit limit ~(\d+) GB\)\. The game and shader compiler can crash with os error 1455 \/ 0xC0000409 when commit runs out\.$/, "Custom and small (up to {0} GB; commit limit ~{1} GB). The game and shader compiler can crash with os error 1455 / 0xC0000409 when commit runs out."],
  [/^Found (\d+) foreign file\(s\) in shader-replace \(Victory \/ ReVictory shader pack detected via \.shader-pack-version\)\. Foreign shader packs use a different layout and cause missing pipelines \/ a black 3D world\.$/, "Found {0} foreign file(s) in shader-replace (Victory / ReVictory shader pack detected via .shader-pack-version). Foreign shader packs use a different layout and cause missing pipelines / a black 3D world."],
  [/^Found (\d+) unrecognized file\(s\) in shader-replace \((\d+) foreign \.dxil\)\. Mixing shader packs from other forks \(Victory, LarpCity, etc\.\) causes missing pipelines and a black 3D world\.$/, "Found {0} unrecognized file(s) in shader-replace ({1} foreign .dxil). Mixing shader packs from other forks (Victory, LarpCity, etc.) causes missing pipelines and a black 3D world."],
  [/^Found (\d+) unrecognized extra file\(s\) in shader-replace\. Clean them so only VIceH's shipped shaders remain\.$/, "Found {0} unrecognized extra file(s) in shader-replace. Clean them so only VIceH's shipped shaders remain."],
  [/^Clean \((\d+) VIceH shader files, no foreign shader packs\)\.$/, "Clean ({0} VIceH shader files, no foreign shader packs)."],
  [/^Removed (\d+) foreign file\(s\) from shader-replace\. Run Prepare Shaders once if needed\.$/, "Removed {0} foreign file(s) from shader-replace. Run Prepare Shaders once if needed."],
  [/^About ([\d.]+) GB, estimated from the files the driver opened for VIceH\. A very large cache makes starting the game slower\. To clear the cache of all games, set Shader Cache Size to Off in the NVIDIA app under Graphics, restart Windows and follow NVIDIA's guide "Deleting NVIDIA Shader Cache files"\.$/, "About {0} GB, estimated from the files the driver opened for VIceH. A very large cache makes starting the game slower. To clear the cache of all games, set Shader Cache Size to Off in the NVIDIA app under Graphics, restart Windows and follow NVIDIA's guide \"Deleting NVIDIA Shader Cache files\"."],
  // A file name only. `Downloading x: cause` is an updater error chain, not a progress line.
  [/^Downloading ([^:]+)$/, "Downloading {0}"],
  [/^SHA-256 mismatch: (.+) does not match a file for (.+)$/, "SHA-256 mismatch: {0} does not match a file for {1}"],
  [/^SHA-256 mismatch for (.+)\. Expected (.+), received (.+)$/, "SHA-256 mismatch for {0}. Expected {1}, received {2}"],
  // PC Setup: reviewed pagefile and DXR rows.
  [/^System managed, but only ([\d.]+) GB free on ([A-Z]:)\. Windows needs about 20 GB free to grow the pagefile, or the game can crash with os error 1455\.$/, 'System managed, but only {0} GB free on {1}. Windows needs about 20 GB free to grow the pagefile, or the game can crash with os error 1455.'],
  [/^Configured with a system-managed pagefile on ([A-Z]:)\. Restart Windows to apply it\.$/, 'Configured with a system-managed pagefile on {0}. Restart Windows to apply it.'],
  [/^Windows did not start the pagefile on ([A-Z]:) after the restart\. Check that the drive is connected, or use Restore previous\.$/, 'Windows did not start the pagefile on {0} after the restart. Check that the drive is connected, or use Restore previous.'],
  [/^DXR tier ([\d.]+) on (.+)\.$/, 'DXR tier {0} on {1}.'],
  [/^Could not be checked \((adapter|device|feature query): 0x([0-9A-F]{8})\)\.$/, 'Could not be checked ({0}: 0x{1}).'],
  [/^(.+) reports DXR tier ([\d.]+) to VIceH\. Its lighting needs tier 1\.1\.$/, '{0} reports DXR tier {1} to VIceH. Its lighting needs tier 1.1.'],
  [/^(.+) reports no DXR support to VIceH\. Its lighting needs tier 1\.1\.$/, '{0} reports no DXR support to VIceH. Its lighting needs tier 1.1.'],
  [/^The NVIDIA driver profile "(.+)" turns DXR off for (.+), so the game cannot use ray tracing\.$/, 'The NVIDIA driver profile "{0}" turns DXR off for {1}, so the game cannot use ray tracing.'],
  [/^An NVIDIA predefined profile turns DXR off for (.+), so the game cannot use ray tracing\.$/, 'An NVIDIA predefined profile turns DXR off for {0}, so the game cannot use ray tracing.'],
  [/^(.+) inherits DXR Off from the NVIDIA global profile, so the game cannot use ray tracing\.$/, '{0} inherits DXR Off from the NVIDIA global profile, so the game cannot use ray tracing.'],
  [/^Select an existing \.(ini|dll) file$/, 'Select an existing .{0} file'],
  [/^Choose a data folder with a regular saves directory: (.+)$/, 'Choose a data folder with a regular saves directory: {0}'],
  [/^Unusable save containers: (.+)\. Choose another backup\.$/, 'Unusable save containers: {0}. Choose another backup.'],
  [/^No story saves in (.+)$/, 'No story saves in {0}'],
  [/^VIceH cannot write to the folder (.+)\.$/, 'VIceH cannot write to the folder {0}.'],
  [/^(?:Backing up saves before installing the update: )?The drive that holds (.+) is full\. Free up space there and try the update again\.$/, 'The drive that holds {0} is full. Free up space there and try the update again.'],
  [/^Cannot replace (.+)\. The active saves must be a regular directory\.$/, 'Cannot replace {0}. The active saves must be a regular directory.'],
  [/^Imported (\d+) save files\./, 'Imported {0} save files.'],
  [/ Your previous VIceH saves were kept in (.+)\.$/, ' Your previous VIceH saves were kept in {0}.'],
]

export function backendText(source: string): string {
  // Keep the launcher's initial label in every language until the scan reports counters.
  if (/^containers\s+scanning for shaders$/i.test(source)) {
    return t('Scanning game shader archives (~1–2 min on first pass)…')
  }
  if (getLanguage() === 'en') return source
  // These notices combine the same translated cause and steps as the Play card.
  if (/^(?:RivaTuner Statistics Server \(RTSS\) |At one point the game waited 20 seconds or longer for the graphics card\.|The game may have timed out waiting for a frame or shader compilation\.|The game crashed inside the NVIDIA driver\.).*\n/.test(source)) {
    return source.split('\n').map(line => t(line)).join('\n')
  }
  if (source === 'No installed vodka-continued build was found. Choose Your game files, or choose its folder') return t(source)
  const shaderFolder = /^The chosen shader folder is not there: (.+)\. Choose it again$/.exec(source)
  if (shaderFolder) return t('The chosen shader folder is not there: {0}. Choose it again', shaderFolder[1])
  const conflict = /^The selected core differs from this installation\. Select (.+)\.$/.exec(source)
  if (conflict) return t('The selected core differs from this installation. Select {0}.', conflict[1])
  const script = /^Missing or linked launcher script: (.+)$/.exec(source)
  if (script) return t('Missing or linked launcher script: {0}', script[1])
  const widePack = /^(?:Warning: )?shader-replace matches launcher build (\S+) \(9-bit wide-tile format\)\. The selected vodka\.exe (.+)$/.exec(source)
  if (widePack) {
    const other = /^is (.+?)\. Mixing tile formats across releases /.exec(widePack[2])
    if (other) return t('shader-replace uses 9-bit tiles (build {0}). The selected vodka.exe is {1}. Mixing formats causes horizontal shadow striping and broken lighting. Use both from the same release.', widePack[1], other[1])
    if (widePack[2].startsWith('has no matching release stamp (custom/dev build).')) return t('shader-replace uses 9-bit tiles (build {0}). This custom/dev vodka.exe has no matching stamp. Builds based on v0.8.1 or older cause horizontal shadow striping. If lighting looks wrong, restore the official vodka.exe from this release.', widePack[1])
  }
  const incomplete = /^Incomplete bundled shader pack \((\d+) missing\) in (.+)\. This is the shader-replace folder next to the selected vodka\.exe: .*Missing files: (.+)$/.exec(source)
  if (incomplete) return t('Incomplete bundled shader pack ({0} missing) in {1}. Restore the matching pack or select the new vodka.exe in Settings → Launcher → Folders → VIceH core. Missing files: {2}', incomplete[1], incomplete[2], incomplete[3])
  const oldShaders = /^(?:Warning: )?The selected shader folder (.+) holds files from an older VIceH release\. This version cannot start with them, and reinstalling does not change the setting\. (.+)$/s.exec(source)
  if (oldShaders) return t('The selected shader folder {0} holds files from an older VIceH release. This version cannot start with them, and reinstalling does not change the setting.', oldShaders[1]) + ' ' + t(oldShaders[2])
  const override = /^The environment variable LARP_SHADER_REPLACE selects the shader folder (.+)\. Remove the variable and restart VIceH to use the bundled shaders\.$/s.exec(source)
  if (override) return t('The environment variable LARP_SHADER_REPLACE selects the shader folder {0}. Remove the variable and restart VIceH to use the bundled shaders.', override[1])
  const foreign = /^Warning: found (\d+) foreign file\(s\) in shader-replace(.*?)\. Foreign shader packs .*Open System → Health → Remove foreign shaders to clean it\.$/.exec(source)
  if (foreign) return t('Warning: found {0} foreign file(s) in shader-replace{1}. Foreign shader packs can cause missing pipelines or a black 3D world. Open System → Health → Remove foreign shaders to clean it.', foreign[1], foreign[2])
  const memory = /^RAM (.+?), swap (.+?), free cache space (.+)$/.exec(source)
  if (memory) return t('RAM {0}, swap {1}, free cache space {2}', memory[1], memory[2], memory[3])
  const gpu = /^(\d+) adapter\(s\): (.+)\. Guest selection unverified\.$/.exec(source)
  if (gpu) return t('{0} adapter(s): {1}. Guest selection unverified.', gpu[1], gpu[2])
  // The expected directory can contain parentheses and is only shown here.
  const missingShaders = /^Missing 'shader-replace' folder next to vodka\.exe \((.+)\)\. Extract the full vodka-win64\.zip archive \(including the shader-replace folder\) into one folder, not just the \.exe files\.$/.exec(source)
  if (missingShaders) {
    return t('Missing shader-replace folder next to vodka.exe. Extract the full vodka-win64.zip archive (including shader-replace) into one folder.') + ' (' + missingShaders[1] + ')'
  }
  const singleKey = /^([A-Za-z0-9_]+) accepts only one key\. Remove extra bindings before saving\.$/.exec(source)
  if (singleKey) return t('{0}: {1}', singleKey[1], t('Keep only one key for this action.'))
  const otherVersion = /^This is version (\S+) of the game\. (Only version .+)$/.exec(source)
  if (otherVersion) return t('This is version {0} of the game.', otherVersion[1]) + ' ' + t(otherVersion[2])
  const badCopy = /^(\S+\.exe) (is version 1\.0\.2\.1 but was changed or damaged\. .+|is damaged or was not copied to the end\. .+)$/.exec(source)
  if (badCopy) return t('{0} ' + badCopy[2], badCopy[1])
  if (/^Could not read a valid header from .*\. Check the game folder and verify the executable\.$/.test(source)) {
    return t('Check the game folder and verify the executable.')
  }
  const tested = /^(.+ · )(VIceH is (?:tested on an AMD Radeon PC|not tested on this brand yet))$/.exec(source)
  if (tested) return tested[1] + t(tested[2])
  const download = /^Could not download (.+)\. (HTTP error (\d{3})\.|Certificate verification failed\.|Connection timed out\.|DNS lookup failed\.|Connection failed\.|Network request failed\.)$/.exec(source)
  if (download) {
    const reason = download[3] ? t('HTTP error {0}.', download[3]) : t(download[2])
    return t('Could not download {0}. {1}', download[1], reason)
  }
  const missingReport = /^(.+)\. Open the run folder to inspect runner-errors\.log\.$/s.exec(source)
  if (missingReport) {
    const failure = /^VIrage failed \((.+)\)$/.exec(missingReport[1])
    const detail = failure ? t('VIrage failed ({0})', failure[1]) : t(missingReport[1])
    return t('{0}. Open the run folder to inspect runner-errors.log.', detail)
  }
  let text = t(source)
  for (const [pattern, template] of formattedMessages) {
    text = text.replace(pattern, (_full, ...args: unknown[]) => {
      const values = args.slice(0, -2).map(String)
      if (template.startsWith('Recommended for ') || template.startsWith('Matches the recommendation ')) {
        values[1] = t(values[1])
      }
      if (template.startsWith('Step ')) values[2] = t(values[2])
      // The stage of a failed DXR query is a fixed word.
      if (template.startsWith('Could not be checked (')) values[0] = t(values[0])
      return t(template, ...values)
    })
  }
  return text
}
