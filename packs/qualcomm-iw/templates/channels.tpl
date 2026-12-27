## iw dev <radio> survey dump: the channels the radio may use, which the
## survey lists one a block whether or not it has been on them.
frequency: {{ channels | int | frequency | join }} MHz [in use]
frequency: {{ channels | int | frequency | join }} MHz
