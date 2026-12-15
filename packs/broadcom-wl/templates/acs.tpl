## acs_cli2 -i <radio> -R: the channel daemon's report. The acs_record
## table is its history of channel changes and why each happened.
<table name="channel_change" key="at" header="ACS-Trigger">
{{ ticks | int }} {{ at | int }} {{ trigger }} {{ chanspec }} {{ bg_noise_dbm | int }} {{ cca | int }} {{ idle | int }}
</table>
