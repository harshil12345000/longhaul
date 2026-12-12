# Notes from the old service

- v1 stored room ids and booking ids as numbers; v2 moved to string ids `room_<n>` and `bk_<n>`.
- v1 times were epoch milliseconds; v2 and later use `YYYY-MM-DDTHH:MMZ` strings (UTC, minutes).
