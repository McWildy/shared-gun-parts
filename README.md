# Shared Gun Parts

Jason and Lucia share the attachments, colors and variants of every gun they both own.

> **Back up your saves first.** Shared parts and colors are written into your save and stay there after you remove the mod.

- What one of them buys for a gun, the other gets too. Attachments are never removed. A gun part can only have one color, so a new color replaces the old one.
- What one of them fits, takes off or recolors changes on the other's gun a few seconds later. The latest change wins.
- **The first time, Jason's look is used wherever their guns differ.** Lucia's colors in those places are replaced.

Which guns they own, ammo and hiding guns from the trunk are left alone.

Two switches under **Settings > PengVIn > Mods**, no hotkeys:

- **Share attachments and colors:** turns the whole mod on or off.
- **Share gun management:** also copies which variant of a gun is chosen in the locker. Turn it off to let each keep their own choice.

## Good to know

- Only for title build 1.0.2.1, single player. It checks the title's version and functions before it changes a color or adds a part.
- After loading a different save, it cannot always tell who changed a gun last. Check your colors then.
- If the title refuses a new color after the old one was taken off, that part stays unpainted on that character. This has not been seen so far.

## Build and test

```sh
cargo build --release --locked
cargo test --release --locked
```

## Credits

By McWildy, MIT License. See `THIRD-PARTY.txt` for the PengVIn mod SDK.
