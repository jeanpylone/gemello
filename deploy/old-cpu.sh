#!/bin/bash
# Runs Gemello as on a NAS: as root, on a processor without AVX2 (a compiler
# may aim at more recent ones without a word), beside an ffmpeg without video
# formats. The ffmpeg it carries must take over.
#
#   deploy/old-cpu.sh <gemello>
#
# A small virtual machine, entirely emulated: a real processor would still run
# some of the recent instructions. Needs qemu-system-x86_64 and a static
# busybox. KERNEL: the Linux to start, else the one of this machine.
set -euo pipefail
GEMELLO=$1
CLIP=$(dirname "$0")/../crates/gemello-core/tests/data/clip.mp4
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
R=$T/root
mkdir -p "$R"/{bin,proc,sys,dev,tmp,files,limited}
cp "$(command -v busybox)" "$R/bin/busybox"
cp "$GEMELLO" "$R/gemello"
cp "$CLIP" "$R/files/"
# The libraries of a program which is not static.
for l in $(ldd "$GEMELLO" 2>/dev/null | grep -o '/[^ ]*' || true); do
	mkdir -p "$R$(dirname "$l")"
	cp -L "$l" "$R$l"
done
cat >"$R/limited/ffmpeg" <<'F'
#!/bin/busybox sh
case "$*" in
*-decoders*) echo " A....D mp3 MP3" ;;
*-encoders*) echo " A....D flac FLAC" ;;
*) exit 1 ;;
esac
F
cat >"$R/init" <<'I'
#!/bin/busybox sh
/bin/busybox --install -s /bin
export PATH=/limited:/bin HOME=/tmp/agent
mount -t proc proc /proc
mount -t sysfs sys /sys
mount -t devtmpfs dev /dev
ip link set lo up
uname -r
grep -m1 'model name' /proc/cpuinfo
/gemello agent --bind 127.0.0.1:7461 --index /tmp/agent.db --root /files --name nas --no-discovery >/tmp/agent.log 2>&1 &
HOME=/tmp/hub /gemello serve --bind 127.0.0.1:7460 --index /tmp/hub.db >/tmp/hub.log 2>&1 &
line=
for i in $(seq 40); do
	line=$(grep -o 'gemello://[^ ]*' /tmp/agent.log | head -1)
	[ -n "$line" ] && wget -q -O /dev/null http://127.0.0.1:7460/api/nodes && break
	sleep 1
done
wget -q -O /dev/null --header 'content-type: application/json' --post-data "{\"line\":\"$line\"}" http://127.0.0.1:7460/api/nodes
for i in $(seq 30); do
	said=$(wget -q -O - http://127.0.0.1:7460/api/nodes | grep -o '"ffmpeg":"[a-z]*"')
	[ -n "$said" ] && break
	sleep 1
done
echo "said $said"
[ "$said" = '"ffmpeg":"full"' ] && echo GEMELLO-OK || tail -n 15 /tmp/agent.log /tmp/hub.log
dmesg | grep -i 'segfault\|trap ' | tail -5
echo o >/proc/sysrq-trigger
sleep 10
I
chmod 755 "$R/init" "$R/limited/ffmpeg"
(cd "$R" && find . | busybox cpio -o -H newc 2>/dev/null) | gzip -1 >"$T/initrd"
KERNEL=${KERNEL:-/boot/vmlinuz-$(uname -r)}
# Readable by root only on Ubuntu.
[ -r "$KERNEL" ] && cp "$KERNEL" "$T/kernel" || sudo cat "$KERNEL" >"$T/kernel"
timeout 240 qemu-system-x86_64 -accel tcg,thread=multi -cpu Westmere -m 1536 -smp 2 -nographic -no-reboot \
	-kernel "$T/kernel" -initrd "$T/initrd" -append "console=ttyS0 quiet panic=-1" </dev/null 2>&1 |
	tee "$T/out" | sed '1,/Booting/d' || true
grep -q GEMELLO-OK "$T/out"
