#!/usr/bin/env python3
"""Records the spoken turn hints (meego/qml/ansagen/<language>/*.mp3).

    make-voice.py de de_DE-thorsten-medium.onnx
    make-voice.py en en_US-kristin-medium.onnx

Whole sentences, one file each, so they sound natural and the phone only has
to play them. Needs the Python package piper-tts and ffmpeg. Both voices are
free of restrictions (Thorsten: CC0, Kristin: public domain recordings).
"""
import io, os, subprocess, sys, wave
from piper import PiperVoice
lang, model = sys.argv[1:3]
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "meego", "qml", "ansagen", lang)
ORD = {"de": ["erste", "zweite", "dritte", "vierte", "fünfte", "sechste", "siebte", "achte"],
       "en": ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth"]}[lang]
if lang == "de":
    T = {"links": "links abbiegen", "rechts": "rechts abbiegen", "leicht_links": "leicht links abbiegen",
         "leicht_rechts": "leicht rechts abbiegen", "scharf_links": "scharf links abbiegen",
         "scharf_rechts": "scharf rechts abbiegen", "halten_links": "links halten", "halten_rechts": "rechts halten",
         "wenden": "wenden", "kreisel": "in den Kreisverkehr fahren", "faehre": "auf die Fähre", "treppe": "über die Treppe"}
    for i, o in enumerate(ORD): T["kreisel%d" % (i + 1)] = "im Kreisverkehr die %s Ausfahrt nehmen" % o
    NUM = {500: "fünfhundert", 200: "zweihundert", 100: "hundert", 50: "fünfzig"}
    far = lambda d, t: "In %s Metern %s." % (NUM[d], t)
    now = lambda t: "Jetzt %s." % t
    X = {"folgen": "Dem Weg weiter folgen.", "neu": "Die Route wird neu berechnet.", "start": "Die Navigation beginnt.",
         "angekommen": "Du hast dein Ziel erreicht.", "gps": "Kein GPS-Empfang."}
    X.update({"ziel_%d" % d: "In %s Metern erreichst du dein Ziel." % NUM[d] for d in NUM})
else:
    T = {"links": "turn left", "rechts": "turn right", "leicht_links": "turn slightly left",
         "leicht_rechts": "turn slightly right", "scharf_links": "turn sharp left", "scharf_rechts": "turn sharp right",
         "halten_links": "keep left", "halten_rechts": "keep right", "wenden": "make a U-turn",
         "kreisel": "enter the roundabout", "faehre": "take the ferry", "treppe": "take the stairs"}
    for i, o in enumerate(ORD): T["kreisel%d" % (i + 1)] = "at the roundabout, take the %s exit" % o
    NUM = {500: "five hundred", 200: "two hundred", 100: "one hundred", 50: "fifty"}
    far = lambda d, t: "In %s metres, %s." % (NUM[d], t)
    now = lambda t: "Now %s." % t
    X = {"folgen": "Continue along the route.", "neu": "Recalculating the route.", "start": "Starting navigation.",
         "angekommen": "You have reached your destination.", "gps": "No GPS signal."}
    X.update({"ziel_%d" % d: "In %s metres, you will reach your destination." % NUM[d] for d in NUM})
S = dict(X)
for k, t in T.items():
    S[k + "_0"] = now(t)
    for d in NUM: S["%s_%d" % (k, d)] = far(d, t)
os.makedirs(OUT, exist_ok=True)
v = PiperVoice.load(model)
for k, t in sorted(S.items()):
    b = io.BytesIO()
    with wave.open(b, "wb") as w: v.synthesize_wav(t, w)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", "-", "-af", "silenceremove=start_periods=1:start_threshold=-50dB,loudnorm=I=-14:TP=-1",
                    "-ar", "22050", "-ac", "1", "-b:a", "40k", "-map_metadata", "-1", os.path.join(OUT, k + ".mp3")], input=b.getvalue(), check=True)
print(lang, len(S), "sentences")
