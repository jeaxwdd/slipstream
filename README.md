<div align="center">

<img src="docs/media/icon.png" width="96" alt="">

# Slipstream

**A game booster for Windows that leaves your picture alone.**

Frees memory, gives the game the processor, tunes 2000 games one by one, records your best moments, and puts everything back when you are done.

[**Download for Windows**](https://github.com/jeaxwdd/slipstream/releases/latest/download/Slipstream-Setup.exe) · [Website](https://jeaxtech.org/apps/slipstream) · [What's new](docs/releases/v1.2.4.md)

![Slipstream running: the detailed boost, game deals, recording and tools](docs/media/demo.gif)

[Watch in full quality (MP4)](https://github.com/jeaxwdd/slipstream/raw/main/docs/media/demo.mp4)

</div>

## What it does

- **Boosts with one press.** Hands back unused memory, slows background programs and switches to the fast power plan. When you close the game all of it goes back by itself, and after 30 minutes without a game too. In the detailed boost you choose the parts yourself.
- **Knows 2000 games.** Each has its type and anti-cheat noted, and gets settings that fit. For many of them, such as Counter-Strike 2, Fortnite, VALORANT and Arma Reforger, it also tunes the game's own settings file, with a backup first.
- **Does not touch the picture unless you ask.** The original preset only changes things you cannot see. Nothing is ever put inside a game.
- **Shows your FPS** in a small counter, in the corner you choose, and tells you whether the graphics card, the processor or memory holds you back.
- **Records and replays.** Record in 30 to 120 FPS, or save the last 10 seconds to 5 minutes with one key. PC sound and microphone have their own volume. Then cut, crop and export the clip.
- **Finds free games and discounts** in Steam, Epic Games, GOG, Xbox and other stores, with prices for your country.
- **Fixes Windows.** Thirty tools: internet repair, drive health, overheating test, startup programs, file search, security check and more. Risky steps offer a restore point first.
- **Stays small.** While you play the window closes itself and only a tiny core stays in the tray.
- **Updates itself.** A button appears when a new version is out. One press installs it, and every update must carry a valid signature.

## Get started

1. Download and run [Slipstream-Setup.exe](https://github.com/jeaxwdd/slipstream/releases/latest/download/Slipstream-Setup.exe). It asks for your language first. The file is not code-signed, so SmartScreen may appear: choose **More info → Run anyway**.
2. Open Slipstream and press **Boost now**, or start a game from the **Games** page. It boosts by itself and stops when the game closes.
3. During a game press **Alt+F8** to save the last seconds, **Alt+F7** to record. You can change the keys. The last seconds are always kept ready, also when nothing is being recorded. On the **Record** page you can limit that to games or turn it off if you want every last frame.

Needs Windows 10 or 11, 64-bit, and no administrator rights. A few settings ask for approval, and say so.

## Honest numbers

No program can promise a fixed gain: it depends on your PC and the game. Slipstream measures your own game before and after instead, so you see the real difference.

| What | Measured on a Ryzen 5 5500, RX 6700 XT, 16 GB |
| --- | --- |
| Memory while you play, replay off | under 15 MB |
| Memory while the last 30 seconds are kept, window closed, 1080p at 60 FPS, AMD card | about 70 MB |
| Memory with the window open | 110 to 160 MB |
| Cost of recording or replay, 1080p at 60 FPS | about 6 to 10 % of the frames in a scene that fills the graphics card |

Tested on AMD only so far. NVIDIA and Intel recording is built in but not yet tested on real cards. On old cards the app tries other ways to capture and encode by itself; if none works, the processor records in up to 720p and 30 FPS.

## Screenshots

![Home: memory and processor live, the boost button and your games](docs/screenshots/home.png)

| Detailed boost | Deals |
| --- | --- |
| ![Each part of the boost with its result](docs/screenshots/boost.png) | ![Free games and discounts with pictures and prices](docs/screenshots/deals.png) |
| **Windows settings** | **Tools** |
| ![Switches that remember the earlier value](docs/screenshots/optimize.png) | ![Tools in groups: speed, repair, internet and more](docs/screenshots/tools.png) |
| **Setup** | **Your games** |
| ![The setup asks for one of 40 languages](docs/screenshots/setup.png) | ![The games found on the PC, ready to play or tune](docs/screenshots/games.png) |

## Languages

The setup and the app speak 40 languages. English and Turkish are written by hand. The other 38 were translated by computer and checked by translating them back, so some sentences may sound odd. If you spot a mistake, please [open an issue](https://github.com/jeaxwdd/slipstream/issues).

## Privacy

No account, no ads, no tracking. The app talks to the internet only for the deals page (your country, to show the right prices), for the internet tests you start, and to ask jeaxtech.org for a new version. You can turn the last one off. Recordings stay on your PC.

## Build it

See [CONTRIBUTING.md](CONTRIBUTING.md). The app is Rust and [Tauri 2](https://tauri.app) with a plain HTML, CSS and JavaScript page.

## License

You may use Slipstream for free. The code is public so you can read it and check what it does. Copying, republishing, selling or rebranding Slipstream or its code is not allowed without written permission; see the [Slipstream License](LICENSE.txt). Parts made by others keep their own licenses, listed in [THIRD-PARTY.txt](THIRD-PARTY.txt).

---

Made by **jeaxwd** · [jeaxtech.org](https://jeaxtech.org) · [GitHub](https://github.com/jeaxwdd)
