**Never change or remove `japanese-1.bin`.** Every acomusic out there fetches it from this place on `main` and only takes it with the sum in [`core/readings.blood`](../../../core/readings.blood). A better one gets the next number, `japanese-2.bin`, and both stay.

`pinyin.bin` is part of the app and may change. `scripts/make-dictionaries.py` makes both, and [NOTICE](NOTICE) says what from.
