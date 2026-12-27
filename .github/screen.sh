# Uses the program as a person would, on an X11 screen that only this script sees.
set -eu
export DISPLAY=:7 CUBBYHOLE_HOME=$PWD/desk CUBBYHOLE_EDITOR=true
c=./target/debug/cubbyhole
Xvfb :7 -screen 0 1280x800x24 & sleep 2
openbox 2>/dev/null & sleep 1
xcompmgr -n & sleep 1
convert -size 1280x800 pattern:checkerboard back.png
display -window root back.png || xsetroot -solid '#35506b'
photo() { xwd -root -silent | convert xwd:- "$1.png"; }
# X and Y of a widget
at() { X= Y=; eval "$(xdotool search --name "^$1\$" getwindowgeometry --shell | grep -E '^(X|Y|WIDTH|HEIGHT)=')"; }
click() { at "$1"; xdotool mousemove $((X + $2)) $((Y + $3)) click "${4:-1}"; sleep 0.6; }
check() { if eval "$2"; then echo "ok    $1"; else echo "WRONG $1"; bad=1; fi; }
bad=0
mkdir desk
for w in Clock Calendar Computer Tally Offices Weather; do $c add $w; done
$c > said.txt 2>&1 & app=$!
sleep 6; photo 1-asked
at Weather; check "Weather asks first" '[ "$WIDTH" = 270 ]'
click Weather 100 85; sleep 5
at Weather; check "Weather draws after Allow" '[ "$WIDTH" = 170 ]'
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
cat said.txt
exit $bad
