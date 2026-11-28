# CW007 socket transport holdout

These four frozen rows exercise one new transport-contract family. Compose renders explicit TCP or UDP settings for a listener and client. An independent fixed Python probe opens both socket types on the same ephemeral loopback address, then serves only the declared transport. An exchange succeeds when a client sends and receives the fixed message on the selected transport. The other transport receives a connection refusal or times out waiting for a reply. The runtime uses owned local sockets. It uses no external address, arbitrary payload, or container runtime.

An exact severity and source check verifies the modeled CW007 result. Evidence identifies the two declarations in the Compose document. The key-only and flattened cross-file text baselines both lose ownership of the identically named keys. Keep the scope of the metrics at the four rows. These rows provide two protocol directions and two matching controls within one family.
