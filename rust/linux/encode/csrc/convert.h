/* Converts RGB pictures to the encoder's format with a Vulkan compute shader.
 * Not scale_vulkan: since FFmpeg 9 it has no 4:2:0 output. */
#ifndef RL_CONVERT_H
#define RL_CONVERT_H
#include "encode.h"
#include <libavutil/frame.h>

struct rl_convert;
/* `device` is a Vulkan device of libavutil. `one_image`: all planes in one image, as Vulkan's encoder
 * wants them; CUDA takes one image for each. On failure NULL, and the reason in `error`. */
struct rl_convert *rl_convert_open(AVBufferRef *device, const struct rl_settings *s, enum AVPixelFormat to,
				   int one_image, char *error, size_t room);
void rl_convert_close(struct rl_convert *c);
/* Both are Vulkan pictures. Does not wait for the GPU: `to` carries the semaphore. */
int rl_convert_run(struct rl_convert *c, AVFrame *from, AVFrame *to, char *error, size_t room);
#endif
