"""Repaint terminal background in alternating colors at a requested 120 Hz."""
import os,time
start=time.monotonic()
i=0
while True:
    os.write(1,[b'\033[41m\033[2J\033[H',b'\033[44m\033[2J\033[H'][i%2])
    i+=1
    time.sleep(max(0,start+i/120-time.monotonic()))
