# App volume

Open the sound card from the speaker in the [panel](panel.md) and choose **Applications**. Playing apps come first. A dimmed name is an app that runs but makes no sound now. Its slider and mute button work: what you set counts from the first sound it plays.

## Which apps show

An app shows when it plays, or when it runs and can play:

- its desktop entry says so (music, video, games, browsers, chat and calls),
- it offers media controls,
- it is connected to the sound server, or it played before.

A row keeps its place while the list is open, also when the app starts or stops. Each stream of an app that plays several has its own row. Notification sounds are not listed; they follow the volume of system sounds.

## How the level is kept

| Sound server | What happens |
| --- | --- |
| PulseAudio | The server keeps the level for the app's next stream. |
| PipeWire with WirePlumber | The panel opens a short, paused stream without sound under the app's name, because WirePlumber keeps the level streams last had. Other mixers can show it for as long as the list is open. |
| Restoring turned off | The panel sets the level when the first stream appears. The first milliseconds can be louder. |

The panel also checks the first stream, once. After that, a level the app sets itself stands.

## Limits

- Apps that share one name, such as programs built on Electron, share one stored level. For them the panel sets the level when the stream appears.
- On PipeWire, an app that has not played since you started using Stilra shows 100%, even if WirePlumber remembers another level.
- Levels above 100% show as 100% and stay until you move the slider.

## What the panel remembers

`~/.local/state/stilra/panel-sound` holds the last level of up to 64 apps, with the names and program under which they played. It never holds what was played. The least recently played app leaves first. Delete the file to forget them all.
