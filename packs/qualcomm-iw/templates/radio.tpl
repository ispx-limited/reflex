## iw dev <radio's first network> info: the channel the radio is on and
## how wide. The radio is named as the kernel names it, phy1, the part of
## the interface's name before -ap.
Interface {{ phy }}-ap{{ _ | int }}
channel {{ channel | int }} ({{ _ }} MHz), width: {{ width | int }} MHz, {{ _ | rest }}
channel {{ channel | int }} ({{ _ }} MHz), width: {{ width | int }} MHz
