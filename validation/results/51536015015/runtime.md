Four snapshot pairs (ABBA); median of trial summaries. 12 paired load rounds; 1 scale pair.

Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 575.482 | 564.325 | 
local cached CLI median ms | 576.607 | 570.512 | 
local warm MCP median ms | 1.459 | 1.352 | 
mounted first CLI ms | 19.394 | 16.893 | 
mounted cached CLI median ms | 20.645 | 17.649 | 
mounted warm MCP median ms | 1.506 | 1.370 | 
fresh consumer median ms | 111.426 | 110.623 | 
64 independent mounted agents, total USS MiB | 880.703 | 793.656 | 
500k mixed MCP median ms | 4.389 | 3.170 | 
500k mixed MCP max ms | 4.893 | 3.969 | 
rust-analyzer shared QPS | 1173.973 | 1227.265 | +4.64%
rust-analyzer shared p95 ms | 8.817 | 8.612 | 
rust-analyzer independent QPS | 915.320 | 1060.947 | +15.50%
rust-analyzer independent p95 ms | 15.546 | 13.435 | 
django shared QPS | 1462.808 | 1542.724 | +5.16%
django shared p95 ms | 7.230 | 7.064 | 
django independent QPS | 1119.128 | 1299.060 | +16.28%
django independent p95 ms | 13.813 | 11.621 | 
