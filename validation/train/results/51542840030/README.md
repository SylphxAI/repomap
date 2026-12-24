# CPU passage encoder ablation

[51542840030](https://github.com/SylphxAI/repomap/actions/runs/51542840030), `4373f5e` vs [no encoder](../51542324247), same protocol and data ([limits](../../issue/README.md)). Region features were unchanged and did not use this encoder.

Panel | n | All@10 original / views / views+encoder | Multi | Top-one | MRR
---|---:|---:|---:|---:|---:
Whole-repository folds |472|319 / 348 / 346|57 / 69 / 70|208 / 240 / 254|.566 / .630 / .650
Open DEV reports |82|57 / 61 / 58|22 / 25 / 24|39 / 42 / 41|.606 / .642 / .628
Same DEV subject queries |82|60 / 58 / 60|24 / 24 / 25|43 / 38 / 39|.653 / .627 / .626

The extra feature raises training-fold MRR, but at the cost of 920.26 s over 636 CPU calls (51,787 pairs, 1,546 ms median, 1,870 ms p95, model loading excluded) with fewer complete hits on DEV reports than the model without it. No adoption.
