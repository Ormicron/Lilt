# Lilt

Lilt is a small local music player for Linux, written in Rust with
[gpui-kit](https://gpui-kit.com). The layout is lifted from deepin-music V23:
library sidebar on the left, song list in the middle, play queue on the right,
player bar floating along the bottom.

![Lilt playing a track, library on the left, player bar at the bottom](assets/screenshot.png)

It is minimal on purpose. There is no database and no plugin system, and
nothing streams. You point it at a folder, it scans the folder, it plays what
is in there. It is built for Wayland first, which mostly means it leans on what
the desktop already offers (MPRIS, the settings portal, a StatusNotifierItem
tray) instead of X11-only tricks.

## What it does

- Scans one music folder recursively, at startup or from the rescan button in
  the title bar. A rescan stops playback and rebuilds the queue.
- Picks up `mp3`, `flac`, `ogg`, `oga`, `opus`, `wav`, `m4a` and `aac` files.
  Playback goes through rodio and symphonia, which cover mp3, flac, vorbis,
  wav and mp4/aac here. Opus has no decoder, so those files show up in the
  list and stay quiet when you hit play.
- Reads tags, duration and embedded cover art with `lofty`. A cover is decoded
  once, when its track starts.
- Queue with click to play, an add-to-queue button on row hover, and a 320px
  queue panel.
- Shuffle, repeat all and repeat one. A shuffle cycle plays every queued track
  once before it reshuffles; Previous walks back through the tracks that
  actually played.
- Search box, a sort cycle (default, title, artist, album, duration) and a
  heart that marks favourites for the session.
- Tray icon with play/pause, previous, next, show, hide and quit.
- MPRIS at `org.mpris.MediaPlayer2.Lilt`, so media keys, the GNOME and KDE
  media widgets and `playerctl` work. `Shuffle` and `LoopStatus` are writable.
- Follows the desktop's light/dark preference and switches while running.
- Closing the window sends it to the tray. Only the tray menu or MPRIS quits
  the process.

## Install

Each release carries `.deb` packages for amd64 and arm64:

```sh
sudo apt install ./lilt_*_amd64.deb
```

They install `/usr/bin/Lilt`, the desktop entry and the icon. There is no APT
repository, so grab the file from the releases page.

## Build

Rust 1.85 or newer (the crate uses edition 2024), a Linux desktop and working
GPU drivers.

```sh
cargo build --release
./target/release/Lilt
```

`~/Music` is scanned on startup. To use another folder:

```sh
LILT_MUSIC_DIR=/path/to/music ./target/release/Lilt
```

Two switches help when poking at the UI: `LILT_FORCE_DARK=1` pins the dark
palette, `LILT_OPEN_QUEUE=1` starts with the queue panel open.

## playerctl

```sh
playerctl -p Lilt play-pause
playerctl -p Lilt next
playerctl -p Lilt metadata
playerctl -p Lilt shuffle on
playerctl -p Lilt volume 0.4
```

## How it is put together

```
GPUI main thread    RootView: list, player bar, queue panel
  command pump      AppCommand from the tray and MPRIS
  state pump        PlaybackState from the playback thread
playback thread     rodio sink, symphonia decoder
tray thread         ksni StatusNotifierItem
MPRIS thread        zbus org.mpris.MediaPlayer2.Lilt
```

Every action, whether it comes from a button, a row click, the tray menu or an
MPRIS call, turns into an `AppCommand`. Window commands are applied through the
window handle; the rest go through `RootView::dispatch`.

The playback thread owns the sink and pushes immutable `PlaybackState`
snapshots to the UI, so the UI never decodes or locks audio state.

## Status

A few honest limitations:

- The waveform in the player bar is a seek control with an animation driven by
  playback. Bar heights are not an FFT of the audio.
- Albums and Artists are grouped lists, one section per album or artist, not
  the cover grid from deepin-music.
- GPUI has no background blur, so the sidebar and player bar are flat surfaces
  rather than frosted glass.
- Favourites live in memory and reset on restart. There are no user playlists
  beyond the queue.
- Tested on GNOME 50 under Wayland. Other desktops should work, but have not
  been tried.
