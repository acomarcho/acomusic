#!/usr/bin/env python3
"""Calls and a lost network, as the player in Android's notification shade sees them. About a minute.

  scripts/test_android_calls.py [case ...]

  pause      a pause pressed during a call stays a pause after it
  headphones headphones that come out during a call don't bring the music back on the loudspeaker
  cover      a cover that couldn't be loaded without a network comes with the next change in the player

The first two only run on an emulator that allows root (one without the Play Store), because only the app and
Android itself may press the notification's button or say that headphones came out.
Uses the helpers of test_android.py, or a copy of them for other emulators, and the first emulator.
Needs a build made with ACOMUSIC_OPEN=1.
"""
import importlib, os, re, sys, time

t = importlib.import_module(os.environ.get("ACOMUSIC_ANDROID_TESTS", "test_android"))


def call(during):
    """Music, a call with `during` in it, and whether the music comes back after it."""
    t.start()
    t.emu("gsm call 5551234")
    try:
        t.until("the pause for the call", lambda: t.session()[0] == "PAUSED" and not t.sounding())
        time.sleep(1)
        during()
        time.sleep(1.5)
    finally: t.emu("gsm cancel 5551234")
    # Without anything in between it takes up to 4 seconds.
    end, back = time.time() + 8, False
    while time.time() < end and not back: back = t.playing(); time.sleep(0.5)
    # Android's call banner takes every tap until it is gone.
    time.sleep(3)
    return back


def rooted():
    if "uid=0" in t.text("id"): return True
    print("      no root here, not checked")


def pause():
    if not rooted(): return
    assert call(lambda: None), "the music comes back after a call"
    # The button in the notification. Keys go to the phone app during a call.
    assert not call(lambda: t.sh(f"am start-foreground-service -n {t.APP}/.Sound -a 2")), "played on after a pause"


def headphones():
    if not rooted(): return
    assert not call(lambda: t.sh("am broadcast -a android.media.AUDIO_BECOMING_NOISY")), "played on through the loudspeaker"


def shade():
    """The title in the notification, and whether a cover is with it."""
    for part in t.text("dumpsys notification --noredact").split("NotificationRecord(")[1:]:
        if f"pkg={t.APP}" in part[:200] and (title := re.search(r"android\.title=(?:String \()?(.*?)\)?$", part, re.M)):
            return title[1], "android.largeIcon=Icon" in part
    return None, False


def cover():
    t.sh(f"run-as {t.APP} rm -rf {t.DATA}/songs")
    t.start()
    t.until("the next song to be here", lambda: t.folder().count(".m4a") >= 2, 45)
    t.until("the first cover", lambda: shade()[1])
    try:
        t.online(False)
        t.key("MEDIA_NEXT")
        t.until("the next song", lambda: t.playing("silver morning"))
        time.sleep(2)
        assert shade() == ("silver morning", False), shade()
    finally: t.online(True)
    # A jump, a pause, anything that changes in the player asks again. The network may take a moment.
    def comes():
        t.key("MEDIA_PAUSE"); time.sleep(1); t.key("MEDIA_PLAY"); time.sleep(2)
        return shade() == ("silver morning", True)
    t.until("the cover", comes, 30)


if __name__ == "__main__":
    os.makedirs(t.SHOTS, exist_ok=True)
    os.makedirs(f"{t.WORK}/scratch", exist_ok=True)
    line, bad = t.connect(), 0
    try:
        t.learn()
        for name in sys.argv[1:] or ["pause", "headphones", "cover"]:
            began = time.time()
            try: globals()[name](); print(f"pass  {name}  ({time.time() - began:.0f} s)", flush=True)
            except AssertionError as e: bad += 1; t.shot(f"fail-{name}"); print(f"FAIL  {name}: {e}", flush=True)
            finally: t.online(True)
    finally: line.terminate()
    sys.exit(bad)
