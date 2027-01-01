# 2027-01-01 Free disk space in the sidebar bar, colors at once

The sidebar bar shows CPU, memory and GPU in percent and the free space of the disk one works on. Only the color of a value changes when it gets tight; no further text appears then. The three buttons of the bar stand together on the left and the values alone on the right. A color comes at once and stays 1 second after the value fell below it.

The free disk space gets its colors at fixed amounts in GB, `warn` from 30 GB and `danger` from 10 GB, as the build folder of one worktree takes 10 GB and more.

Why: the free space should be visible without pointing at anything, and a color that waits for seconds of high readings comes too late.

Replaces 138, which kept the free space in the explanation only, and the wait of 10 seconds before a color changed.
