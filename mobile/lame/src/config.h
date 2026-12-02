/* For LAME 3.100 on 64- and 32-bit phones. Everything optional is left out. */
#ifndef OFA_LAME_CONFIG_H
#define OFA_LAME_CONFIG_H
#include <stdint.h>
#include <limits.h>
#define STDC_HEADERS 1
#define HAVE_ERRNO_H 1
#define HAVE_FCNTL_H 1
#define HAVE_LIMITS_H 1
#define HAVE_STDINT_H 1
#define HAVE_INTTYPES_H 1
#define HAVE_STRING_H 1
#define HAVE_STDLIB_H 1
#define HAVE_STRCHR 1
#define HAVE_MEMCPY 1
#define PACKAGE "lame"
#define VERSION "3.100"
#define PROTOTYPES 1
#define USE_FAST_LOG 1
#define NOANALYSIS 1
#define HAVE_IEEE754_FLOAT32_T 1
typedef float ieee754_float32_t;
typedef double ieee754_float64_t;
typedef long double ieee854_float80_t;
#endif
