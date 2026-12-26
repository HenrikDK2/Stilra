# App volume

Open the sound card from the speaker in the [panel](panel.md) and choose **Applications**. Playing apps come first. Dimmed names indicate silent apps. Set their volume or mute them before playback.

## Which apps show

The list includes playing apps and running apps that meet any of these conditions.

- Their desktop entry indicates audio support, as for music, video, games, browsers, chat and calls.
- They offer media controls.
- They’re connected to the sound server or played before.

Rows keep their place through playback changes while the list stays open. Each stream has its own slider. If a stream disappears during a drag, the slider won’t switch to another stream. Playing streams take priority when all 64 rows are occupied. Notification sounds and desktop cues are excluded.

## How the level is kept

PulseAudio or WirePlumber on PipeWire keeps the level. The panel sends it when you release the slider. On PipeWire a short, silent stream carries the app name without connecting to any output, so headphones and screens stay asleep.

**not known yet** means the server hasn’t reported a level. The slider still works.

Apps that set their own volume at startup keep it. The row shows that volume.

## When the start can be louder

Without server confirmation, the panel applies your choice once when the first stream appears. You might hear the previous level for a few milliseconds, even on mute. This can happen when

- the sound server disables volume restoration,
- the app first plays under an unexpected name,
- several apps share one name, as some Electron programs do.

Levels above 100% show as 100% until you move the slider. Setting a playing app to 0% drops its left-right balance.

## What the panel remembers

`~/.local/state/stilra/panel-sound` holds up to 64 app identities within 64 KiB. It records neither levels nor playback content. The least recently played app leaves first. Delete the file to forget them all.
