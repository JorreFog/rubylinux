#define VK_NO_PROTOTYPES
#include "convert.h"
#include "convert.spv.h"
#include <libavutil/error.h>
#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_vulkan.h>
#include <libavutil/mem.h>
#include <libavutil/version.h>
#include <stdio.h>
#include <string.h>

#define NEW_QUEUES (LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(59, 34, 100))
/* FFmpeg 9 may create its queues with flags, and only this call finds such a queue. */
#if LIBAVUTIL_VERSION_MAJOR >= 61
#define QUEUE2(X) X(GetDeviceQueue2)
#else
#define QUEUE2(X)
#endif
#define DEVICE_FUNCTIONS(X) \
	X(CreateSampler) X(DestroySampler) X(CreateDescriptorSetLayout) X(DestroyDescriptorSetLayout) \
	X(CreatePipelineLayout) X(DestroyPipelineLayout) X(CreateShaderModule) X(DestroyShaderModule) \
	X(CreateComputePipelines) X(DestroyPipeline) X(CreateDescriptorPool) X(DestroyDescriptorPool) \
	X(AllocateDescriptorSets) X(UpdateDescriptorSets) X(CreateCommandPool) X(DestroyCommandPool) \
	X(AllocateCommandBuffers) X(BeginCommandBuffer) X(EndCommandBuffer) X(CmdPipelineBarrier) \
	X(CmdBindPipeline) X(CmdBindDescriptorSets) X(CmdPushConstants) X(CmdDispatch) X(CreateFence) \
	X(DestroyFence) X(WaitForFences) X(ResetFences) X(CreateImageView) X(DestroyImageView) \
	X(GetDeviceQueue) QUEUE2(X) X(QueueSubmit)
#define SLOTS 4

struct parameters { float rows[3][4], texel[2], code; };

/* What one submission uses until its fence says that it is done */
struct slot {
	VkCommandBuffer commands;
	VkDescriptorSet set;
	VkFence fence;
	VkImageView views[4];
	AVFrame *from, *to;
	int busy;
};

struct rl_convert {
	AVBufferRef *device_ref, *frames;
	AVHWDeviceContext *device;
	VkDevice vk;
	const VkAllocationCallbacks *alloc;
	int family;
	VkQueue queue;
	VkSampler sampler;
	VkDescriptorSetLayout set_layout;
	VkPipelineLayout layout;
	VkPipeline pipeline;
	VkDescriptorPool sets;
	VkCommandPool pool;
	struct slot slots[SLOTS];
	unsigned next;
	int planes, full_chroma, width, height;
	struct parameters parameters;
#define X(name) PFN_vk##name name;
	DEVICE_FUNCTIONS(X)
#undef X
};

static int fail(char *error, size_t room, const char *what, VkResult code)
{
	snprintf(error, room, "converting on the GPU: %s (Vulkan %d)", what, code);
	return AVERROR_EXTERNAL;
}

/* A family that only computes runs beside the graphics of a game, not behind them. */
static int compute_family(const AVVulkanDeviceContext *vk)
{
#if NEW_QUEUES
	int any = -1;
	for (int i = 0; i < vk->nb_qf; i++) {
		if (!(vk->qf[i].flags & VK_QUEUE_COMPUTE_BIT) || vk->qf[i].num < 1) continue;
		if (!(vk->qf[i].flags & VK_QUEUE_GRAPHICS_BIT)) return vk->qf[i].idx;
		if (any < 0) any = vk->qf[i].idx;
	}
	return any;
#else
	return vk->nb_comp_queues > 0 ? vk->queue_family_comp_index : -1;
#endif
}

static void lock_queue(struct rl_convert *c, int lock)
{
#if !NEW_QUEUES || FF_API_VULKAN_SYNC_QUEUES
	AVVulkanDeviceContext *vk = c->device->hwctx;
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wdeprecated-declarations"
	if (lock && vk->lock_queue) vk->lock_queue(c->device, c->family, 0);
	if (!lock && vk->unlock_queue) vk->unlock_queue(c->device, c->family, 0);
#pragma GCC diagnostic pop
#endif
}

static void set_parameters(struct rl_convert *c, const struct rl_settings *s)
{
	const double red = s->matrix == AVCOL_SPC_BT709 ? .2126 : s->matrix == AVCOL_SPC_BT2020_NCL ? .2627 : .299;
	const double blue = s->matrix == AVCOL_SPC_BT709 ? .0722 : s->matrix == AVCOL_SPC_BT2020_NCL ? .0593 : .114;
	const double green = 1 - red - blue, unit = s->ten_bit ? 4 : 1, most = s->ten_bit ? 1023 : 255;
	const double luma = s->full_range ? most : 219 * unit, chroma = s->full_range ? most : 224 * unit;
	const double middle = 128 * unit, rows[3][4] = {
		{ red * luma, green * luma, blue * luma, s->full_range ? 0 : 16 * unit },
		{ -red / (2 - 2 * blue) * chroma, -green / (2 - 2 * blue) * chroma, chroma / 2, middle },
		{ chroma / 2, -green / (2 - 2 * red) * chroma, -blue / (2 - 2 * red) * chroma, middle },
	};
	for (int i = 0; i < 3; i++)
		for (int j = 0; j < 4; j++) c->parameters.rows[i][j] = rows[i][j];
	c->parameters.texel[0] = 1.f / s->width;
	c->parameters.texel[1] = 1.f / s->height;
	/* P010 and its like keep the ten bits at the top of sixteen. */
	c->parameters.code = s->ten_bit ? 64.f / 65535 : 1.f / 255;
}

static int make_pipeline(struct rl_convert *c, char *error, size_t room)
{
	const VkBool32 full_chroma = c->full_chroma;
	const VkSpecializationMapEntry entry = { 0, 0, sizeof(full_chroma) };
	const VkSpecializationInfo constants = { 1, &entry, sizeof(full_chroma), &full_chroma };
	const VkDescriptorSetLayoutBinding bindings[] = {
		{ 0, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1, VK_SHADER_STAGE_COMPUTE_BIT, NULL },
		{ 1, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, 3, VK_SHADER_STAGE_COMPUTE_BIT, NULL },
	};
	const VkPushConstantRange range = { VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(struct parameters) };
	const VkDescriptorPoolSize sizes[] = {
		{ VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, SLOTS }, { VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, 3 * SLOTS },
	};
	VkDescriptorSetLayout layouts[SLOTS];
	VkDescriptorSet sets[SLOTS];
	VkCommandBuffer commands[SLOTS];
	VkShaderModule module = VK_NULL_HANDLE;
	VkResult r;

#define TRY(call) if ((r = c->call) != VK_SUCCESS) { \
		if (module) c->DestroyShaderModule(c->vk, module, c->alloc); \
		return fail(error, room, #call, r); }
	TRY(CreateSampler(c->vk, &(VkSamplerCreateInfo){
		.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO, .magFilter = VK_FILTER_LINEAR, .minFilter = VK_FILTER_LINEAR,
		.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE, .addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
		.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE }, c->alloc, &c->sampler));
	TRY(CreateDescriptorSetLayout(c->vk, &(VkDescriptorSetLayoutCreateInfo){
		.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, .bindingCount = 2, .pBindings = bindings },
		c->alloc, &c->set_layout));
	TRY(CreatePipelineLayout(c->vk, &(VkPipelineLayoutCreateInfo){
		.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, .setLayoutCount = 1, .pSetLayouts = &c->set_layout,
		.pushConstantRangeCount = 1, .pPushConstantRanges = &range }, c->alloc, &c->layout));
	TRY(CreateShaderModule(c->vk, &(VkShaderModuleCreateInfo){
		.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, .codeSize = sizeof(rl_convert_code),
		.pCode = rl_convert_code }, c->alloc, &module));
	TRY(CreateComputePipelines(c->vk, VK_NULL_HANDLE, 1, &(VkComputePipelineCreateInfo){
		.sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO, .layout = c->layout, .stage = {
			.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = VK_SHADER_STAGE_COMPUTE_BIT,
			.module = module, .pName = "main", .pSpecializationInfo = &constants } }, c->alloc, &c->pipeline));
	c->DestroyShaderModule(c->vk, module, c->alloc);
	module = VK_NULL_HANDLE;
	TRY(CreateDescriptorPool(c->vk, &(VkDescriptorPoolCreateInfo){
		.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, .maxSets = SLOTS, .poolSizeCount = 2,
		.pPoolSizes = sizes }, c->alloc, &c->sets));
	for (int i = 0; i < SLOTS; i++) layouts[i] = c->set_layout;
	TRY(AllocateDescriptorSets(c->vk, &(VkDescriptorSetAllocateInfo){
		.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, .descriptorPool = c->sets,
		.descriptorSetCount = SLOTS, .pSetLayouts = layouts }, sets));
	TRY(CreateCommandPool(c->vk, &(VkCommandPoolCreateInfo){
		.sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
		.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT, .queueFamilyIndex = c->family }, c->alloc, &c->pool));
	TRY(AllocateCommandBuffers(c->vk, &(VkCommandBufferAllocateInfo){
		.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, .commandPool = c->pool,
		.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY, .commandBufferCount = SLOTS }, commands));
	for (int i = 0; i < SLOTS; i++) {
		c->slots[i].set = sets[i];
		c->slots[i].commands = commands[i];
		TRY(CreateFence(c->vk, &(VkFenceCreateInfo){ .sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO }, c->alloc,
				&c->slots[i].fence));
	}
	return 0;
#undef TRY
}

struct rl_convert *rl_convert_open(AVBufferRef *device, const struct rl_settings *s, enum AVPixelFormat to,
				   int one_image, char *error, size_t room)
{
	struct rl_convert *c = av_mallocz(sizeof(*c));
	AVVulkanDeviceContext *vk;
	AVHWFramesContext *frames;
	PFN_vkGetDeviceProcAddr get;
	int ret;

	if (!c || !(c->device_ref = av_buffer_ref(device))) {
		snprintf(error, room, "no memory for the conversion");
		av_free(c);
		return NULL;
	}
	c->device = (AVHWDeviceContext *)device->data;
	vk = c->device->hwctx;
	c->vk = vk->act_dev;
	c->alloc = vk->alloc;
	c->family = compute_family(vk);
	c->width = s->width;
	c->height = s->height;
	c->full_chroma = s->yuv444;
	c->planes = s->yuv444 ? 3 : 2;
	if (c->family < 0 || !vk->device_features.features.shaderStorageImageWriteWithoutFormat) {
		snprintf(error, room, "this GPU's Vulkan driver cannot convert pictures");
		goto fail;
	}
	get = (PFN_vkGetDeviceProcAddr)vk->get_proc_addr(vk->inst, "vkGetDeviceProcAddr");
#define X(name) if (!get || !(c->name = (PFN_vk##name)get(c->vk, "vk" #name))) { \
		snprintf(error, room, "the Vulkan driver has no vk" #name); goto fail; }
	DEVICE_FUNCTIONS(X)
#undef X
#if LIBAVUTIL_VERSION_MAJOR >= 61
	if (vk->queue_flags) c->GetDeviceQueue2(c->vk, &(VkDeviceQueueInfo2){
		.sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_INFO_2, .flags = vk->queue_flags, .queueFamilyIndex = c->family }, &c->queue);
	else
#endif
	c->GetDeviceQueue(c->vk, c->family, 0, &c->queue);
	if (!c->queue) {
		snprintf(error, room, "the Vulkan driver gives no queue to convert pictures on");
		goto fail;
	}
	set_parameters(c, s);
	if (make_pipeline(c, error, room) < 0) goto fail;

	c->frames = av_hwframe_ctx_alloc(device);
	if (!c->frames) {
		snprintf(error, room, "no memory for GPU pictures");
		goto fail;
	}
	frames = (AVHWFramesContext *)c->frames->data;
	frames->format = AV_PIX_FMT_VULKAN;
	frames->sw_format = to;
	frames->width = s->width;
	frames->height = s->height;
	if (!one_image) ((AVVulkanFramesContext *)frames->hwctx)->flags = AV_VK_FRAME_FLAG_DISABLE_MULTIPLANE;
	ret = av_hwframe_ctx_init(c->frames);
	if (ret >= 0 && ((AVVulkanFramesContext *)frames->hwctx)->usage & VK_IMAGE_USAGE_STORAGE_BIT) return c;
	if (ret >= 0) ret = AVERROR(ENOSYS);
	snprintf(error, room, "GPU pictures for the encoder: %s", av_err2str(ret));
fail:
	rl_convert_close(c);
	return NULL;
}

/* Waits until the GPU is done with a slot and lets go of what it used. */
static VkResult retire(struct rl_convert *c, struct slot *slot)
{
	VkResult r = VK_SUCCESS;

	if (slot->busy) r = c->WaitForFences(c->vk, 1, &slot->fence, VK_TRUE, 1000000000ull);
	if (r != VK_SUCCESS) return r;
	if (slot->busy) r = c->ResetFences(c->vk, 1, &slot->fence);
	slot->busy = 0;
	for (int i = 0; i < 4; i++) {
		if (slot->views[i]) c->DestroyImageView(c->vk, slot->views[i], c->alloc);
		slot->views[i] = VK_NULL_HANDLE;
	}
	av_frame_free(&slot->from);
	av_frame_free(&slot->to);
	return r;
}

void rl_convert_close(struct rl_convert *c)
{
	if (!c) return;
	for (int i = 0; i < SLOTS; i++) {
		/* A GPU that hangs keeps its objects: freeing them would be worse than the leak. */
		if (c->slots[i].fence && retire(c, &c->slots[i]) == VK_TIMEOUT) return;
		if (c->slots[i].fence) c->DestroyFence(c->vk, c->slots[i].fence, c->alloc);
	}
	if (c->pool) c->DestroyCommandPool(c->vk, c->pool, c->alloc);
	if (c->sets) c->DestroyDescriptorPool(c->vk, c->sets, c->alloc);
	if (c->pipeline) c->DestroyPipeline(c->vk, c->pipeline, c->alloc);
	if (c->layout) c->DestroyPipelineLayout(c->vk, c->layout, c->alloc);
	if (c->set_layout) c->DestroyDescriptorSetLayout(c->vk, c->set_layout, c->alloc);
	if (c->sampler) c->DestroySampler(c->vk, c->sampler, c->alloc);
	av_buffer_unref(&c->frames);
	av_buffer_unref(&c->device_ref);
	av_free(c);
}

static int images_of(const AVVkFrame *f)
{
	int n = 0;
	while (n < AV_NUM_DATA_POINTERS && f->img[n]) n++;
	return n;
}

static VkResult view(struct rl_convert *c, VkImage image, VkFormat format, VkImageAspectFlags aspect, VkImageUsageFlags usage,
		     int swap, VkImageView *view)
{
	const VkImageViewUsageCreateInfo use = {
		.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_USAGE_CREATE_INFO, .usage = usage };
	return c->CreateImageView(c->vk, &(VkImageViewCreateInfo){
		.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, .pNext = &use, .image = image,
		.viewType = VK_IMAGE_VIEW_TYPE_2D, .format = format,
		.components = { .r = swap ? VK_COMPONENT_SWIZZLE_B : VK_COMPONENT_SWIZZLE_IDENTITY,
				.b = swap ? VK_COMPONENT_SWIZZLE_R : VK_COMPONENT_SWIZZLE_IDENTITY },
		.subresourceRange = { aspect, 0, 1, 0, 1 } }, c->alloc, view);
}

/* Takes a picture's images over for `layout`, and collects what to wait for and to signal. */
static void take(struct rl_convert *c, VkCommandBuffer commands, AVVkFrame *f, int n, VkImageLayout layout, VkAccessFlags access,
		 VkSemaphore *sems, uint64_t *waits, uint64_t *signals, uint32_t *count)
{
	VkImageMemoryBarrier barriers[AV_NUM_DATA_POINTERS];

	for (int i = 0; i < n; i++) {
		const uint32_t from = f->queue_family[i];
		const int moves = from != VK_QUEUE_FAMILY_IGNORED && from != (uint32_t)c->family;
		barriers[i] = (VkImageMemoryBarrier){
			.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, .srcAccessMask = 0, .dstAccessMask = access,
			.oldLayout = f->layout[i], .newLayout = layout,
			.srcQueueFamilyIndex = moves ? from : VK_QUEUE_FAMILY_IGNORED,
			.dstQueueFamilyIndex = moves ? (uint32_t)c->family : VK_QUEUE_FAMILY_IGNORED,
			.image = f->img[i], .subresourceRange = { VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1 } };
		sems[*count] = f->sem[i];
		waits[*count] = f->sem_value[i];
		signals[(*count)++] = f->sem_value[i] + 1;
	}
	c->CmdPipelineBarrier(commands, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 0, NULL, 0,
			      NULL, n, barriers);
}
/* The submission was accepted: the picture's state is what it leaves behind. */
static void leave(struct rl_convert *c, AVVkFrame *f, int n, VkImageLayout layout, VkAccessFlags access)
{
	for (int i = 0; i < n; i++) {
		f->sem_value[i]++;
		f->layout[i] = layout;
		f->access[i] = access;
		if (f->queue_family[i] != VK_QUEUE_FAMILY_IGNORED) f->queue_family[i] = c->family;
	}
}

int rl_convert_run(struct rl_convert *c, AVFrame *from, AVFrame *to, char *error, size_t room)
{
	static const VkFormat singles[2] = { VK_FORMAT_R8_UNORM, VK_FORMAT_R16_UNORM };
	static const VkFormat pairs[2] = { VK_FORMAT_R8G8_UNORM, VK_FORMAT_R16G16_UNORM };
	const int wide = c->parameters.code != 1.f / 255;
	struct slot *slot = &c->slots[c->next++ % SLOTS];
	AVHWFramesContext *in_frames = (AVHWFramesContext *)from->hw_frames_ctx->data, *out_frames;
	AVVulkanFramesContext *in_vk = in_frames->hwctx, *out_vk;
	/* FFmpeg 9 keeps blue-first pictures, imported ones too, in images of a red-first format. */
	const int swap = (in_frames->sw_format == AV_PIX_FMT_BGR0 || in_frames->sw_format == AV_PIX_FMT_BGRA) &&
			 in_vk->format[0] == VK_FORMAT_R8G8B8A8_UNORM;
	AVVkFrame *in = (AVVkFrame *)from->data[0], *out;
	VkSemaphore sems[2 * AV_NUM_DATA_POINTERS];
	uint64_t waits[2 * AV_NUM_DATA_POINTERS], signals[2 * AV_NUM_DATA_POINTERS];
	VkPipelineStageFlags stages[2 * AV_NUM_DATA_POINTERS];
	VkDescriptorImageInfo source, target[3];
	uint32_t count = 0;
	int ret, images;
	VkResult r;

	if ((r = retire(c, slot)) != VK_SUCCESS) return fail(error, room, "the GPU does not answer", r);
	ret = av_hwframe_get_buffer(c->frames, to, 0);
	if (ret < 0) {
		snprintf(error, room, "no GPU picture for the encoder: %s", av_err2str(ret));
		return ret;
	}
	slot->from = av_frame_clone(from);
	slot->to = av_frame_clone(to);
	if (!slot->from || !slot->to) {
		snprintf(error, room, "no memory for a picture");
		return AVERROR(ENOMEM);
	}
	out = (AVVkFrame *)to->data[0];
	out_frames = (AVHWFramesContext *)c->frames->data;
	out_vk = out_frames->hwctx;
	images = images_of(out);

	r = view(c, in->img[0], in_vk->format[0], VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_USAGE_SAMPLED_BIT, swap,
		 &slot->views[3]);
	source = (VkDescriptorImageInfo){ c->sampler, slot->views[3], VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL };
	for (int i = 0; i < c->planes && r == VK_SUCCESS; i++) {
		/* One image for each plane, or one with all */
		r = view(c, out->img[images > 1 ? i : 0], i && !c->full_chroma ? pairs[wide] : singles[wide],
			 images > 1 ? VK_IMAGE_ASPECT_COLOR_BIT : VK_IMAGE_ASPECT_PLANE_0_BIT << i, VK_IMAGE_USAGE_STORAGE_BIT, 0,
			 &slot->views[i]);
	}
	if (r != VK_SUCCESS) return fail(error, room, "a view of a picture", r);
	for (int i = 0; i < 3; i++)
		target[i] = (VkDescriptorImageInfo){ VK_NULL_HANDLE, slot->views[i < c->planes ? i : 1], VK_IMAGE_LAYOUT_GENERAL };
	c->UpdateDescriptorSets(c->vk, 2, (VkWriteDescriptorSet[]){
		{ .sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = slot->set, .dstBinding = 0, .descriptorCount = 1,
		  .descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, .pImageInfo = &source },
		{ .sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = slot->set, .dstBinding = 1, .descriptorCount = 3,
		  .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, .pImageInfo = target } }, 0, NULL);

	in_vk->lock_frame(in_frames, in);
	out_vk->lock_frame(out_frames, out);
	r = c->BeginCommandBuffer(slot->commands, &(VkCommandBufferBeginInfo){
		.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO, .flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT });
	if (r == VK_SUCCESS) {
		const int step = c->full_chroma ? 8 : 16;
		take(c, slot->commands, in, 1, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_ACCESS_SHADER_READ_BIT, sems, waits, signals,
		     &count);
		take(c, slot->commands, out, images, VK_IMAGE_LAYOUT_GENERAL, VK_ACCESS_SHADER_WRITE_BIT, sems, waits, signals, &count);
		c->CmdBindPipeline(slot->commands, VK_PIPELINE_BIND_POINT_COMPUTE, c->pipeline);
		c->CmdBindDescriptorSets(slot->commands, VK_PIPELINE_BIND_POINT_COMPUTE, c->layout, 0, 1, &slot->set, 0, NULL);
		c->CmdPushConstants(slot->commands, c->layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(c->parameters), &c->parameters);
		c->CmdDispatch(slot->commands, (c->width + step - 1) / step, (c->height + step - 1) / step, 1);
		r = c->EndCommandBuffer(slot->commands);
	}
	if (r == VK_SUCCESS) {
		const VkTimelineSemaphoreSubmitInfo values = {
			.sType = VK_STRUCTURE_TYPE_TIMELINE_SEMAPHORE_SUBMIT_INFO, .waitSemaphoreValueCount = count,
			.pWaitSemaphoreValues = waits, .signalSemaphoreValueCount = count, .pSignalSemaphoreValues = signals };
		for (uint32_t i = 0; i < count; i++) stages[i] = VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT;
		lock_queue(c, 1);
		r = c->QueueSubmit(c->queue, 1, &(VkSubmitInfo){
			.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO, .pNext = &values, .waitSemaphoreCount = count, .pWaitSemaphores = sems,
			.pWaitDstStageMask = stages, .commandBufferCount = 1, .pCommandBuffers = &slot->commands,
			.signalSemaphoreCount = count, .pSignalSemaphores = sems }, slot->fence);
		lock_queue(c, 0);
	}
	if (r == VK_SUCCESS) {
		slot->busy = 1;
		leave(c, in, 1, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_ACCESS_SHADER_READ_BIT);
		leave(c, out, images, VK_IMAGE_LAYOUT_GENERAL, VK_ACCESS_SHADER_WRITE_BIT);
	}
	out_vk->unlock_frame(out_frames, out);
	in_vk->unlock_frame(in_frames, in);
	return r == VK_SUCCESS ? 0 : fail(error, room, "starting the conversion", r);
}
