# Uses the program as a person would, on an X11 screen that only this script sees.
set -eu
export DISPLAY=:7 CUBBYHOLE_HOME=$PWD/desk CUBBYHOLE_EDITOR=true
c=./target/debug/cubbyhole
# The screen's own memory is a file here, so a photo is what a monitor would show.
mkdir -p seen; Xvfb :7 -screen 0 1280x800x24 -fbdir seen & sleep 2
openbox 2>/dev/null & sleep 1
hsetroot -add '#35506b' -add '#e8b04a' -gradient 60
picom --backend xrender --config /dev/null > picom.txt 2>&1 & sleep 2
photo() { convert xwd:seen/Xvfb_screen0 "$1.png"; }
# X and Y of a widget
at() { X=0 Y=0 WIDTH=0; eval "$(xdotool search --name "^$1\$" getwindowgeometry --shell 2>/dev/null | grep -E '^(X|Y|WIDTH)=' || true)"; }
click() { at "$1"; xdotool mousemove $((X + $2)) $((Y + $3)) click "${4:-1}"; sleep 0.6; }
check() { if eval "$2"; then echo "ok    $1"; else echo "WRONG $1"; bad=1; fi; }
bad=0
mkdir desk
for w in Clock Calendar Computer Tally Offices Weather; do $c add $w; done
$c > said.txt 2>&1 & app=$!
sleep 6; photo 1-asked
at Clock; corner=$(convert 1-asked.png -format "%[fx:round(255*p{$X,$Y}.r)] %[fx:round(255*p{$X,$Y}.g)] %[fx:round(255*p{$X,$Y}.b)]" info:)
beside=$(convert 1-asked.png -format "%[fx:round(255*p{$((X-3)),$Y}.r)] %[fx:round(255*p{$((X-3)),$Y}.g)] %[fx:round(255*p{$((X-3)),$Y}.b)]" info:)
echo "corner of the clock: $corner, beside it: $beside"
check "the background shows through the corner" 'python3 -c "import sys; a=list(map(int, sys.argv[1:])); sys.exit(max(abs(x-y) for x, y in zip(a[:3], a[3:])) > 8)" $corner $beside'
at Weather; check "Weather asks first" '[ "$WIDTH" = 270 ]'
click Weather 100 85; sleep 5
at Weather; check "Weather draws after Allow" '[ "$WIDTH" = 170 ]'
cat > desk/Probe.widget <<'END'
//! needs: web api.open-meteo.com
//! every: 5s
fn draw() {
    this.degrees = web("https://api.open-meteo.com/v1/forecast?latitude=51.51&longitude=-0.13&current=temperature_2m")?.current?.temperature_2m;
    text(this.degrees ?? "...", #{size: 40, width: 200, height: 60, fill: "#eeb932", click: "keep"})
}
fn click(name) { }
END
sleep 2; click Probe 130 85
for i in $(seq 15); do sleep 2; click Probe 100 30; grep -q '"degrees": [-0-9]' desk/kept/Probe.json && break; done
check "an answer from the web arrives" 'grep "\"degrees\": [-0-9]" desk/kept/Probe.json'
rm desk/Probe.widget; sleep 2
check "a deleted file closes its widget" '! xdotool search --name "^Probe\$" >/dev/null'
for i in 1 2 3; do click Tally 120 150; done
check "three clicks are counted" 'grep -q "\"count\": 3" desk/kept/Tally.json'
at Clock; xdotool mousemove $((X + 20)) $((Y + 20)) mousedown 1; xdotool mousemove 200 300; sleep 0.2; xdotool mousemove 120 120; sleep 0.2; xdotool mouseup 1; sleep 0.6
at Clock; check "Clock moved to 100,100" '[ "$X,$Y" = 100,100 ]'
click Offices 20 20 3; at Offices; check "Offices shows its menu" '[ "$WIDTH" = 270 ]'
cp desk/Tally.widget keep.txt; echo 'fn draw( {' > desk/Tally.widget; sleep 2
at Tally; check "Tally shows its mistake" '[ "$WIDTH" = 270 ]'
photo 2-used
cp keep.txt desk/Tally.widget; sleep 2; click Tally 120 150
check "Tally still remembers after a mistake" 'grep -q "\"count\": 4" desk/kept/Tally.json'
click Offices 100 103; check "Offices is put away" '! xdotool search --name "^Offices\$" >/dev/null'
$c show Offices; sleep 2; check "Offices comes back" 'xdotool search --name "^Offices\$" >/dev/null'
photo 3-back
ps -o rss,cputime,comm -p $app
click Clock 20 20 3; click Clock 130 143; sleep 1
check "it closes from the menu" '! kill -0 $app 2>/dev/null'
cat said.txt picom.txt
exit $bad
