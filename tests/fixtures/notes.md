# Team budget

Hours are billed at one rate.

```vinex
hourly = 50 USD/h
overtime = 1.5
```

| not | vinex |
|-----|-------|

```vinex
table timesheet
| who | hours: h | cost = hours * hourly |
| --- | -------: | --------------------: |
| ana |       10 |               500 USD |
| bo  |        4 |               200 USD |

total = SUM(timesheet.cost)  # => 700 USD
```

```vinex skip
x =   1
```
