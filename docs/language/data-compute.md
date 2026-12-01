# Reproducible Data and Compute Blocks

Kollyx supports `data` and `compute` blocks so tables and charts are generated deterministically, cached by content hash, and guarded against silent input changes.

## `data` Blocks

Declare local data inputs and pin their cryptographic digest with `!blake3("...")`:

```kollyx
data bench {
    results = "data/benchmarks.csv" !blake3("a1b2c3...");
}
```

During evaluation, Kollyx reads each file and verifies its BLAKE3 digest. If the file is missing (`E0501`) or its bytes differ from `!blake3(...)` (`E0502`), compilation fails immediately.

## `compute` Blocks

`compute` turns a `data` entry (or file path) into a cached TeX fragment usable anywhere via `\klxuse{<name>}`:

```kollyx
compute perf_table {
    from: bench.results;
    kind: "table";
    caption: "Benchmark Latency";
    label: "tab:latency";
    columns: ["method", "latency_ms"];
}

compute perf_chart {
    from: bench.results;
    kind: "bar";
    x: "method";
    y: "latency_ms";
    caption: "Latency Comparison";
    label: "fig:latency";
}
```

Supported `kind` values:
- `"table"`: generates a LaTeX `table`/`tabular` environment from CSV/TSV.
- `"chart"`, `"plot"`, `"bar"`, `"line"`: generates a PGFPlots `figure`/`tikzpicture` axis plot.

For custom generators, use `run:` instead of `kind:`:

```kollyx
compute custom_plot {
    from: bench.results;
    run: "python scripts/plot.py";
}
```

The command runs in a fixed deterministic environment (`LC_ALL=C`, `LANG=C`, `TZ=UTC`, `SOURCE_DATE_EPOCH=0`, `PYTHONHASHSEED=0`, `KOLLYX_COMPUTE=1`, `KOLLYX_INPUT`, `KOLLYX_INPUTS`), and its stdout is cached under `.kollyx/cache/compute/<blake3_key>.tex`.

## Updating Data Hashes

When a data file changes intentionally, recompute and update `!blake3("...")` digests in `data` blocks with:

```bash
kollyx data lock
# or update hashes before running a command:
kollyx build --update-hashes
```
