"""One deterministic visible response per injected key."""
import os,tty
tty.setraw(0)
i=0
while True:
    os.write(1,[b'\033[41m\033[2J\033[H',b'\033[44m\033[2J\033[H'][i%2])
    if not os.read(0,1): break
    i+=1
