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

Outputs are cached under `.kollyx/cache/compute/<blake3_key>.tex` using the BLAKE3 hash of the compute parameters and input data digests.
