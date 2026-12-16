#include "shapes.h"
#include <math.h>
#include <stdint.h>

/* the area of a circle, in hundredths */
int64_t shapes_circle(double radius) { return llround(3.141592653589793 * pow(radius, 2) * CENTS); }
