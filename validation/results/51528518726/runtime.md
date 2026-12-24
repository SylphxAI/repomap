Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 593.388 | 602.106 | 
local cached CLI median ms | 603.310 | 605.315 | 
local warm MCP median ms | 1.621 | 1.380 | 
mounted first CLI ms | 20.397 | 18.887 | 
mounted cached CLI median ms | 21.885 | 19.314 | 
mounted warm MCP median ms | 1.541 | 1.664 | 
fresh consumer median ms | 112.058 | 112.621 | 
64 independent mounted agents, total USS MiB | 886.859 | 820.387 | 
500k mixed MCP median ms | 4.571 | 3.305 | 
500k mixed MCP max ms | 5.214 | 3.786 | 
rust-analyzer shared QPS | 1152.070 | 1133.168 | -0.38%
rust-analyzer shared p95 ms | 8.881 | 9.161 | 
rust-analyzer independent QPS | 865.140 | 973.714 | +10.39%
rust-analyzer independent p95 ms | 16.343 | 13.849 | 
django shared QPS | 1450.876 | 1410.429 | -1.25%
django shared p95 ms | 7.185 | 7.385 | 
django independent QPS | 1071.284 | 1235.087 | +15.83%
django independent p95 ms | 13.554 | 12.250 | 
