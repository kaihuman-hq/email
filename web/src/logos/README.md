# Service logos

Monochrome brand marks from [Simple Icons](https://simpleicons.org) (CC0-1.0), copied in so the
build needs no extra dependency. Used as CSS masks for sender tiles (`app.css`, "Service logos").

- From simple-icons 16.39.0: all files except the four below (incl. `n26`).
- From simple-icons 11.0.0 (later removed upstream): `amazon`, `microsoft`, `linkedin`, `slack`.

The marks are trademarks of their owners; they are shown only to identify the sender of a mail.
To add one: copy `<slug>.svg`, add a rule in `app.css` and the `slug` in
`server/src/web/templates/services.rs`.

Banks without a simple-icons mark (comdirect, Trade Republic, BW-Bank, ING, Consorsbank) have an empty slug in
`services.rs`: a brand-colored monogram tile, no file.
