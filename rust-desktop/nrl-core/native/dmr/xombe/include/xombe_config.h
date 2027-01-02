#ifndef XOMBE_CONFIG_H
#define XOMBE_CONFIG_H

#define XOMBE_HAVE_ENCODER 1
#define XOMBE_HAVE_DSTAR 0
#define XOMBE_KERNELS_Q15 0

#if defined(__GNUC__)
#define XOMBE_API __attribute__((visibility("default")))
#else
#define XOMBE_API
#endif

#endif
