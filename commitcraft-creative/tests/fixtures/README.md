`sample.mp4` is a synthetic FFmpeg test pattern generated for CommitCraft with `ffmpeg -f lavfi -i testsrc2=size=64x48:rate=8 -t 2 -c:v mpeg4 -q:v 12 -map_metadata -1 -movflags faststart sample.mp4`.

`live.webm` is the same synthetic pattern generated with `ffmpeg -f lavfi -i testsrc2=size=64x48:rate=8 -t 2.5 -c:v libvpx-vp9 -crf 38 -b:v 0 -live 1 -map_metadata -1 live.webm`. Live mode omits the duration and seek table.
