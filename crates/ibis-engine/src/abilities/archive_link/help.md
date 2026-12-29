```sh
ibis archive-link https://example.com/
ibis archive-link https://example.com/ --save
```

Wayback gets the public URL. With `--json`, the result provides `data.snapshot_url`
and `data.snapshot_date` when it has a snapshot. Only `--save` asks Wayback to
make a public snapshot if the check finds none. The `archive_link` AI tool can
only look up an existing snapshot.
