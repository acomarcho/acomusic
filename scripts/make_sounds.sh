#!/usr/bin/env bash
# Makes app/fixtures/folder: four seconds of sound in every kind of file the app reads, for the tests. Second number k is
# a tone of 300 + 60 k Hz, which begins with a wave going up. Needs ffmpeg.
set -euo pipefail
cd "$(dirname "$0")/../app/fixtures"
rm -rf folder; mkdir -p folder/Disc/deep; cd folder
make() { ffmpeg -v error -y -bitexact -f lavfi -i "aevalsrc=0.6*sin(2*PI*(300+60*floor(t))*(t-floor(t))):s=${rate:-44100}:d=4" "$@"; }
ffmpeg -v error -y -f lavfi -i color=c=0x3b6ea5:s=64x64:d=1 -frames:v 1 blue.png
ffmpeg -v error -y -f lavfi -i color=c=0xa53b3b:s=64x64:d=1 -frames:v 1 red.jpg
named() { echo -metadata "title=$1" -metadata "artist=Someone" -metadata "album=Tones"; }
cover() { echo -i "$1" -map 0:a -map 1:v -c:v copy -disposition:v attached_pic; }
make $(cover red.jpg) $(named CBR) -c:a libmp3lame -b:a 64k -id3v2_version 3 "1 cbr.mp3"
make $(named VBR) -c:a libmp3lame -q:a 7 "2 vbr.mp3"
make -c:a libmp3lame -b:a 64k -write_xing 0 -id3v2_version 0 "10 bare.mp3"
make $(cover blue.png) $(named AAC) -c:a aac -b:a 64k Disc/aac.m4a
make -c:a aac -b:a 64k Disc/adts.aac
rate=22050 make $(cover blue.png) $(named FLAC) -c:a flac Disc/flac.flac
make $(named Vorbis) -ac 2 -c:a libvorbis -q:a 1 Disc/vorbis.ogg
rate=48000 make $(named Opus) -c:a libopus -b:a 48k Disc/opus.opus
rate=8000 make -c:a pcm_s16le Disc/deep/16.wav
rate=8000 make -c:a pcm_f32le Disc/deep/float.wav
rate=8000 make -c:a pcm_s24be Disc/deep/24.aiff
rate=8000 make -c:a pcm_s16le -f aiff Disc/deep/little.aifc
rm blue.png red.jpg
# These only look like music.
echo "not a song" > Disc/broken.mp3
echo "words" > Disc/notes.txt
echo "hidden" > ._hidden.mp3
