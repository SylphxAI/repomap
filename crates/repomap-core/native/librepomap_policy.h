#ifndef SILEX_f6864022137ac8eb996f9159bd962b804cf5207cf1d4148ffe3c6763ea4114e3_H
#define SILEX_f6864022137ac8eb996f9159bd962b804cf5207cf1d4148ffe3c6763ea4114e3_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

uint64_t repomap_policy_color_tier(uint64_t score);
uint64_t repomap_policy_clamp_points(uint64_t score, uint64_t max_points);
uint64_t repomap_policy_badge_width(uint64_t char_len);
uint64_t repomap_policy_valid_replacement(uint64_t repl_len, uint64_t has_nul);
uint64_t repomap_policy_valid_byte_range(uint64_t start, uint64_t end, uint64_t source_len);

#endif /* SILEX_f6864022137ac8eb996f9159bd962b804cf5207cf1d4148ffe3c6763ea4114e3_H */
