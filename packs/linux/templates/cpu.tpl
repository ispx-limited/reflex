## /proc/cpuinfo: the processor, as its architecture names it (x86 and
## ARM "model name", older ARM "Processor", the board on "Hardware").
model name : {{ cpu_model | phrase }}
Processor : {{ cpu_model | phrase }}
Hardware : {{ cpu_hardware | phrase }}
