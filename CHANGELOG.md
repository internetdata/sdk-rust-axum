# Changelog

What each release changed for you, newest first. Each line is a commit's summary, linked to its full description and diff.

## 3.0.19 - 2027-01-01

### Fixes

- Require internetdata 4.9.3 to reject empty block condition lists ([`89f7266`](https://github.com/internetdata/sdk-rust-axum/commit/89f7266a3c3360b7318056afce19c5bd77a807cc)). If you used `block_condition(vec![])` to look up visitors without blocking them, omit `block_condition`.

## 3.0.18 - 2026-12-30

### Fixes

- Require internetdata 4.9.2: refuse an array where an object belongs, more crawlers ([`52bc8ff`](https://github.com/internetdata/sdk-rust-axum/commit/52bc8ffdf0776014b9cf67c67164c8ec3b798ece))

## 3.0.17 - 2026-12-29

### Fixes

- Require internetdata 4.9.1: read forwarded ports, refuse a split password ([`f9fc20b`](https://github.com/internetdata/sdk-rust-axum/commit/f9fc20b294bd5033779ce3e4feb39c1d00f6eb34))

## 3.0.16 - 2026-12-28

### Features

- Require internetdata 4.9.0: a proxy's match, long batch lines, 5 more crawlers ([`7d2b44e`](https://github.com/internetdata/sdk-rust-axum/commit/7d2b44e61e36dc6501a19f7adcbf01c6ecce8f4d))

## 3.0.15 - 2026-12-27

### Fixes

- Require internetdata 4.8.1: an empty any-of entry is ignored, and 4 more crawlers are read ([`55e53c1`](https://github.com/internetdata/sdk-rust-axum/commit/55e53c1a66473fe6bcdb3b406a02b9689b6dd2ed))

## 3.0.14 - 2026-12-26

### Features

- Require internetdata 4.8.0: a wrong base URL is logged, a login in it never printed ([`419958e`](https://github.com/internetdata/sdk-rust-axum/commit/419958e84cce5f0bc96c873cd5e1f003eff9e80f))

### Fixes

- Log each reason for a 500 and name the route Found rejected on ([`3cb1177`](https://github.com/internetdata/sdk-rust-axum/commit/3cb1177821e612933c6e661f2c312e07650e9aab))

## 3.0.13 - 2026-12-24

### Fixes

- Require internetdata 4.7.1: {:?} no longer prints a key or a token ([`a0dddf8`](https://github.com/internetdata/sdk-rust-axum/commit/a0dddf8d6ce6ce3f3f7bbdd1985ba3e3d3e4c11c))

## 3.0.12 - 2026-12-24

### Features

- Require internetdata 4.7.0: a refused key and a failed lookup are logged, and a long User-Agent no longer gets past a block ([`d152920`](https://github.com/internetdata/sdk-rust-axum/commit/d15292059f883ab981660bb083c18a70dbb4366d))

### Fixes

- A 500 answers the visitor {"error":"internal error"} and tells your log why ([`0017d54`](https://github.com/internetdata/sdk-rust-axum/commit/0017d541d78ae3e665625134a6021c760b5fd118))
- Read a header holding bytes past ASCII, rather than as if it were not sent ([`f920af6`](https://github.com/internetdata/sdk-rust-axum/commit/f920af6963e8b144fcd6b267e4d39f85cf5b3857))
- Read the peer from axum's MockConnectInfo when no ConnectInfo is set ([`51f8736`](https://github.com/internetdata/sdk-rust-axum/commit/51f8736c2c00bf36a26be29dea02be1e9aee7b75))

## 3.0.11 - 2026-12-23

### Fixes

- Require internetdata 4.6.2: the middleware warns once of a non-public client address, whatever the address ([`1a9ad58`](https://github.com/internetdata/sdk-rust-axum/commit/1a9ad58ae62aabbeec131916e724e3edc0b32d69))
- README: say a Tor node, as is_tor does ([`98a0f35`](https://github.com/internetdata/sdk-rust-axum/commit/98a0f3570a72e57040571da6e692797f866cd4b9))

## 3.0.10 - 2026-12-21

### Fixes

- Require internetdata 4.6.1: a NaN bound is refused when the middleware is built ([`ea79f4f`](https://github.com/internetdata/sdk-rust-axum/commit/ea79f4f2fa5333b87a6d37343596439e4a83c59c))

## 3.0.9 - 2026-12-19

### Fixes

- Require internetdata 4.6.0: allow_bots sends the User-Agent of 13 more named crawlers ([`6fbbe3d`](https://github.com/internetdata/sdk-rust-axum/commit/6fbbe3d5291b0e45aa0b8810b09d2bad68f6c93d))

## 3.0.8 - 2026-12-16

### Features

- Require internetdata 4.5.0: is_place and place, and a capped answer's new message ([`583f0fd`](https://github.com/internetdata/sdk-rust-axum/commit/583f0fd88a71ca024b68282a2b5db94ae8e39a35))

## 3.0.7 - 2026-12-11

### Features

- Require internetdata 4.4.0: a domain answer's ip_ranges.domains and a range's domain, and 9 more named crawlers ([`55c406f`](https://github.com/internetdata/sdk-rust-axum/commit/55c406f7840ba594fe2a60d35440097fd1cbedd6))

## 3.0.6 - 2026-12-09

### Fixes

- Require internetdata 4.3.2: serde_json 1.0.157, past three of its advisories ([`8637e2c`](https://github.com/internetdata/sdk-rust-axum/commit/8637e2c9218b8e5a9bc464c936fa7d14aaad0533))

## 3.0.5 - 2026-12-08

### Fixes

- Require internetdata 4.3.1: allow_bots sends the User-Agent of 36 more named crawlers ([`069ea9e`](https://github.com/internetdata/sdk-rust-axum/commit/069ea9ecdd2785e40dc6020a54c02f2fbd01ffea))

## 3.0.4 - 2026-12-07

### Features

- Require internetdata 4.3.0: a spent quota's 429 is logged once a minute ([`b09e5d2`](https://github.com/internetdata/sdk-rust-axum/commit/b09e5d261db76e488effeee675ab771794062c6c))

## 3.0.3 - 2026-12-05

### Features

- Require internetdata 4.2.0: is_ispproxy and ispproxy, an ISP proxy ([`617daea`](https://github.com/internetdata/sdk-rust-axum/commit/617daea35bc054a59c9ba70e229de1438814497e))

## 3.0.2 - 2026-12-04

### Fixes

- Require internetdata 4.1.1: an API key holding characters past ASCII is sent as UTF-8 ([`7b79d06`](https://github.com/internetdata/sdk-rust-axum/commit/7b79d066315781bd11a3fed98beb3ab5cda242ce))
- Read every X-Forwarded-For line as one list ([`78bc51d`](https://github.com/internetdata/sdk-rust-axum/commit/78bc51ddf0fb4f5255bc01acd470457a5c9e078f))

## 3.0.1 - 2026-12-03

### Features

- Require internetdata 4.1.0: reverse_ip, reverse_asn, reverse_ns, reverse_mx and a domain's company ([`9d70dc8`](https://github.com/internetdata/sdk-rust-axum/commit/9d70dc870112b381cc41743638489161c2093633))

## 3.0.0 - 2026-11-29

### Breaking changes

- Require internetdata 4.0.0: a capped lookup is a failed one, and an absent member reads None ([`6205371`](https://github.com/internetdata/sdk-rust-axum/commit/62053717a13964bab73505ad44ba680cbf53066c))

## 2.0.13 - 2026-11-29

### Features

- Require internetdata 3.9.0: a lookup without a key is read without the company and abuse contact ([`e1fe78e`](https://github.com/internetdata/sdk-rust-axum/commit/e1fe78e8b6321d9c1e2420a797e600b6f466f9cf))

## 2.0.12 - 2026-11-28

### Features

- Require internetdata 3.8.0: allow_bots sends only a crawler's User-Agent, at most four an address ([`12a036f`](https://github.com/internetdata/sdk-rust-axum/commit/12a036f6c394a5acab8bd40ae32f51b40b774cfc))

## 2.0.11 - 2026-11-27

### Features

- Require internetdata 3.7.0: a keyless lookup is read without the network's type ([`76dee46`](https://github.com/internetdata/sdk-rust-axum/commit/76dee46a5b58174a93c20b995b8ed34eb16d63a7))

## 2.0.10 - 2026-11-26

### Features

- Require internetdata 3.6.0: a keyless lookup is read again ([`50fd758`](https://github.com/internetdata/sdk-rust-axum/commit/50fd758800927cafce3deae0e08abd8cf05dafa3))

## 2.0.9 - 2026-11-25

### Features

- Require internetdata 3.5.0: allow_bots lets a verified crawler through ([`080e248`](https://github.com/internetdata/sdk-rust-axum/commit/080e24814808c8523b1904bc20b67247384f2330))

## 2.0.8 - 2026-11-24

### Features

- Require internetdata 3.4.0: a condition on a list member matches any element ([`4ed46e2`](https://github.com/internetdata/sdk-rust-axum/commit/4ed46e259c42bdcd60c19c0e2dea0def085a3b3b))

## 2.0.7 - 2026-11-23

### Fixes

- Require futures-util 0.3.31, past RUSTSEC-2020-0062 ([`3821baf`](https://github.com/internetdata/sdk-rust-axum/commit/3821bafec2695640b56803f7fb3a556b7479a01d))
- Require internetdata 3.3.2: futures-util 0.3.31, past RUSTSEC-2020-0062 ([`0f684c0`](https://github.com/internetdata/sdk-rust-axum/commit/0f684c0a0482d5a726f8f65f415006e7db6ea6a2))

## 2.0.6 - 2026-11-23

### Fixes

- Require internetdata 3.3.1, on spec 2026.11.22 ([`2409816`](https://github.com/internetdata/sdk-rust-axum/commit/240981660061be9ce216903f9a7d7b8608d40790))

## 2.0.5 - 2026-11-22

### Features

- Require internetdata 3.3.0: is_bot on every answer, and a paid answer's bot ([`98aaecd`](https://github.com/internetdata/sdk-rust-axum/commit/98aaecd110ac119e65dd5b9da91488def807f7f9))

## 2.0.4 - 2026-11-20

### Fixes

- Require internetdata 3.2.0: a paid domain answer's hosting, co-hosted domains, home page, redirects and backlinks ([`867183a`](https://github.com/internetdata/sdk-rust-axum/commit/867183aceebe3bf225984b73f3ede9897239d920))

## 2.0.3 - 2026-11-20

### Fixes

- Require internetdata 3.1.2: a reduced answer is cached a minute at most ([`bb2f90e`](https://github.com/internetdata/sdk-rust-axum/commit/bb2f90e611076f899aa7222ef5057417fa681f57))

## 2.0.2 - 2026-11-18

### Fixes

- Require internetdata 3.1.1: the spec as republished ([`285671f`](https://github.com/internetdata/sdk-rust-axum/commit/285671f5c717889e0b405e93be07f8e1913f4557))

## 2.0.1 - 2026-11-17

### Features

- Require internetdata 3.1.0: cap_reached on a paid answer past its overage cap ([`5f010c0`](https://github.com/internetdata/sdk-rust-axum/commit/5f010c0488add256cd5f74fbd3abcba9c60af297))

## 2.0.0 - 2026-11-16

### Breaking changes

- Require internetdata 3.0.0: a vocabulary value it was not built with comes back as served ([`3026fb9`](https://github.com/internetdata/sdk-rust-axum/commit/3026fb99f18138d937cb95c33a8ec33f69f940e1))

## 1.0.3 - 2026-11-16

### Features

- Require internetdata 2.12.0: an AS's rank, neighbors and hosted domains ([`5b577b8`](https://github.com/internetdata/sdk-rust-axum/commit/5b577b8292fecb40c70e68b327bcd572694dead4))

## 1.0.2 - 2026-11-15

### Features

- Require internetdata 2.11.0: hosted_domains lists its 10 most popular domains ([`c3f02a7`](https://github.com/internetdata/sdk-rust-axum/commit/c3f02a7e7c223a196791bf477acf4f60ef986384))

## 1.0.1 - 2026-11-14

### Fixes

- Require internetdata 2.10.1: a 403 can mean the key lacks the ip.lookup scope ([`3cd8d6c`](https://github.com/internetdata/sdk-rust-axum/commit/3cd8d6ca7b85c8215f58f8671134e3b1db6cc48f))

## 1.0.0 - 2026-11-14

### Features

- Attach the visitor's InternetData record to every request, read with the `Found` extractor: the location, the network and the company behind the address, and the anonymity and hosting flags your plan serves ([`03d1649`](https://github.com/internetdata/sdk-rust-axum/commit/03d1649240473212a5280a8bceab9d3f99442f3f))
- Refuse a request with a `block_condition` written in the shape of a result or read from JSON, by country, network type, anonymity or any other member, with 403 or an `on_blocked` of your own ([`03d1649`](https://github.com/internetdata/sdk-rust-axum/commit/03d1649240473212a5280a8bceab9d3f99442f3f))
- Choose where the client address comes from: axum's `ConnectInfo` by default, `xff`, `header` for a header your edge writes, or a closure of your own ([`03d1649`](https://github.com/internetdata/sdk-rust-axum/commit/03d1649240473212a5280a8bceab9d3f99442f3f))
- Fail open on any lookup failure unless `fail_closed` is set, with a 2500 ms bound, no retry and a cache per layer by default ([`03d1649`](https://github.com/internetdata/sdk-rust-axum/commit/03d1649240473212a5280a8bceab9d3f99442f3f))
