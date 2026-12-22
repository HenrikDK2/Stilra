# App volume

Open the sound card from the speaker in the [panel](panel.md) and choose **Applications**. Playing apps come first. A dimmed name is an app that runs but makes no sound now. Its slider and mute button work: what you set counts from the first sound it plays.

## Which apps show

An app shows when it plays, or when it runs and can play:

- its desktop entry says so (music, video, games, browsers, chat and calls),
- it offers media controls,
- it is connected to the sound server, or it played before.

A row keeps its place while the list is open, also when the app starts or stops. Each stream of an app that plays several has its own row. Notification sounds are not listed; they follow the volume of system sounds.

## How the level is kept

The sound server keeps it: PulseAudio itself, or WirePlumber on PipeWire. The panel hands over the level when you let go of the slider. On PipeWire it does so with a short stream that carries the name of the app, has no sound and is connected to no output, so headphones and screens stay asleep.

**not known yet** beside a name means that the server did not tell the level. The slider works all the same.

An app that sets its own volume when it starts keeps that volume, and the row shows it.

## When the start can be louder

The panel sets the level itself, once, when the first stream appears if the server did not confirm it. The first milliseconds can then have the old level, or be heard although the app is muted. This happens when:

- restoring stream volumes is turned off in the sound server,
- the app plays under another name than expected the first time,
- several apps share one name, as programs built on Electron do.

Levels above 100% show as 100% and stay until you move the slider. Moving a playing app to 0% drops its balance between left and right.

## What the panel remembers

`~/.local/state/stilra/panel-sound` holds the names under which up to 64 apps played. It holds no levels and never what was played. The least recently played app leaves first. Delete the file to forget them all.
