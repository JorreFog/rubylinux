// Decoder buffers: import, YCbCr conversion, and a small cache of both.
#include "internal.h"

static bool same_key(const ConversionKey &a, const ConversionKey &b) {
    return a.format == b.format && a.external_format == b.external_format && a.range == b.range &&
           a.x_offset == b.x_offset && a.y_offset == b.y_offset && a.filter == b.filter;
}

static void conversion_destroy(hp_renderer *r, Conversion *c) {
    const VkApi &vk = r->vk;
    vk.vkDestroyPipeline(r->device, c->pipeline, nullptr);
    vk.vkDestroyDescriptorPool(r->device, c->pool, nullptr);
    vk.vkDestroyPipelineLayout(r->device, c->layout, nullptr);
    vk.vkDestroyDescriptorSetLayout(r->device, c->set_layout, nullptr);
    vk.vkDestroySampler(r->device, c->sampler, nullptr);
    vk.vkDestroySamplerYcbcrConversion(r->device, c->conversion, nullptr);
    *c = {};
}

static hp_result conversion_build(hp_renderer *r, const ConversionKey &key, Conversion *c) {
    const VkApi &vk = r->vk;
    c->key = key;

    VkExternalFormatANDROID external = {VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID};
    external.externalFormat = key.external_format;
    VkSamplerYcbcrConversionCreateInfo ci = {VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_CREATE_INFO};
    ci.pNext = key.format == VK_FORMAT_UNDEFINED ? &external : nullptr;
    ci.format = key.format;
    // The stream is BT.2020 non-constant luminance. The driver's own suggestion can be BT.709.
    ci.ycbcrModel = VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_2020;
    ci.ycbcrRange = key.range;
    ci.xChromaOffset = key.x_offset;
    ci.yChromaOffset = key.y_offset;
    ci.chromaFilter = key.filter;
    VkResult res = vk.vkCreateSamplerYcbcrConversion(r->device, &ci, nullptr, &c->conversion);
    if (res) return fail_vk(res, "vkCreateSamplerYcbcrConversion");

    VkSamplerYcbcrConversionInfo info = {VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO, nullptr, c->conversion};
    VkSamplerCreateInfo si = {VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO, &info};
    si.magFilter = si.minFilter = key.filter;
    si.addressModeU = si.addressModeV = si.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    res = vk.vkCreateSampler(r->device, &si, nullptr, &c->sampler);
    if (res) return fail_vk(res, "vkCreateSampler");

    VkDescriptorSetLayoutBinding binding = {0, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1,
                                            VK_SHADER_STAGE_FRAGMENT_BIT, &c->sampler};
    VkDescriptorSetLayoutCreateInfo li = {VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO};
    li.bindingCount = 1;
    li.pBindings = &binding;
    res = vk.vkCreateDescriptorSetLayout(r->device, &li, nullptr, &c->set_layout);
    if (res) return fail_vk(res, "vkCreateDescriptorSetLayout");

    VkPushConstantRange range = {VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(Push)};
    VkPipelineLayoutCreateInfo pi = {VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
    pi.setLayoutCount = 1;
    pi.pSetLayouts = &c->set_layout;
    pi.pushConstantRangeCount = 1;
    pi.pPushConstantRanges = &range;
    res = vk.vkCreatePipelineLayout(r->device, &pi, nullptr, &c->layout);
    if (res) return fail_vk(res, "vkCreatePipelineLayout");

    // A multi-planar sampler may take several descriptors; three planes is the most there are.
    VkDescriptorPoolSize size = {VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, MAX_IMPORTS * 3};
    VkDescriptorPoolCreateInfo di = {VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
    di.flags = VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT;
    di.maxSets = MAX_IMPORTS;
    di.poolSizeCount = 1;
    di.pPoolSizes = &size;
    res = vk.vkCreateDescriptorPool(r->device, &di, nullptr, &c->pool);
    return res ? fail_vk(res, "vkCreateDescriptorPool") : HP_OK;
}

static void import_destroy(hp_renderer *r, Import *i) {
    const VkApi &vk = r->vk;
    if (!i->buffer) return;
    if (i->set) vk.vkFreeDescriptorSets(r->device, i->conv->pool, 1, &i->set);
    vk.vkDestroyImageView(r->device, i->view, nullptr);
    vk.vkDestroyImage(r->device, i->image, nullptr);
    vk.vkFreeMemory(r->device, i->memory, nullptr);
    platform_buffer_release(i->buffer);
    *i = {};
}

static void drop_everything(hp_renderer *r) {
    r->vk.vkDeviceWaitIdle(r->device);
    for (Import &i : r->imports) import_destroy(r, &i);
    for (uint32_t c = 0; c < r->conversion_count; c++) conversion_destroy(r, &r->conversions[c]);
    r->conversion_count = 0;
}

static hp_result conversion_get(hp_renderer *r, const ConversionKey &key, Conversion **out) {
    for (uint32_t i = 0; i < r->conversion_count; i++)
        if (same_key(r->conversions[i].key, key)) return *out = &r->conversions[i], HP_OK;
    // Only happens if a decoder keeps inventing formats. Start again rather than grow.
    if (r->conversion_count == MAX_CONVERSIONS) drop_everything(r);
    Conversion *c = &r->conversions[r->conversion_count];
    hp_result res = conversion_build(r, key, c);
    if (res) return conversion_destroy(r, c), res;
    r->conversion_count++;
    *out = c;
    return HP_OK;
}

static hp_result import_build(hp_renderer *r, AHardwareBuffer *buffer, const BufferDesc &desc, int full_range, Import *i) {
    const VkApi &vk = r->vk;
    VkAndroidHardwareBufferFormatPropertiesANDROID fmt = {VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_FORMAT_PROPERTIES_ANDROID};
    VkAndroidHardwareBufferPropertiesANDROID props = {VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_PROPERTIES_ANDROID, &fmt};
    VkResult res = vk.vkGetAndroidHardwareBufferPropertiesANDROID(r->device, buffer, &props);
    if (res) return fail_vk(res, "vkGetAndroidHardwareBufferProperties");
    if (!props.memoryTypeBits) return fail(HP_ERR_UNSUPPORTED, "decoder buffer has no usable memory type");

    const VkFormatFeatureFlags f = fmt.formatFeatures;
    if (!(f & (VK_FORMAT_FEATURE_MIDPOINT_CHROMA_SAMPLES_BIT | VK_FORMAT_FEATURE_COSITED_CHROMA_SAMPLES_BIT)))
        return fail(HP_ERR_UNSUPPORTED, "decoder buffer is not YCbCr (VkFormat %d, external 0x%llx)", (int)fmt.format,
                    (unsigned long long)fmt.externalFormat);

    ConversionKey key = {};
    key.format = fmt.format;
    key.external_format = fmt.format == VK_FORMAT_UNDEFINED ? fmt.externalFormat : 0;
    key.range = full_range ? VK_SAMPLER_YCBCR_RANGE_ITU_FULL : VK_SAMPLER_YCBCR_RANGE_ITU_NARROW;
    key.x_offset = fmt.suggestedXChromaOffset;
    key.y_offset = fmt.suggestedYChromaOffset;
    if (!(f & VK_FORMAT_FEATURE_MIDPOINT_CHROMA_SAMPLES_BIT)) key.x_offset = key.y_offset = VK_CHROMA_LOCATION_COSITED_EVEN;
    if (!(f & VK_FORMAT_FEATURE_COSITED_CHROMA_SAMPLES_BIT)) key.x_offset = key.y_offset = VK_CHROMA_LOCATION_MIDPOINT;
    const VkFormatFeatureFlags linear =
        VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT | VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_LINEAR_FILTER_BIT;
    key.filter = (f & linear) == linear ? VK_FILTER_LINEAR : VK_FILTER_NEAREST;
    Conversion *c;
    hp_result hr = conversion_get(r, key, &c);
    if (hr) return hr;

    platform_buffer_acquire(buffer);
    i->buffer = buffer;
    i->width = desc.width;
    i->height = desc.height;
    i->full_range = full_range;
    i->conv = c;

    VkExternalFormatANDROID external = {VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID};
    external.externalFormat = key.external_format;
    VkExternalMemoryImageCreateInfo memory_info = {VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_IMAGE_CREATE_INFO};
    memory_info.pNext = key.format == VK_FORMAT_UNDEFINED ? &external : nullptr;
    memory_info.handleTypes = VK_EXTERNAL_MEMORY_HANDLE_TYPE_ANDROID_HARDWARE_BUFFER_BIT_ANDROID;
    VkImageCreateInfo ii = {VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, &memory_info};
    ii.imageType = VK_IMAGE_TYPE_2D;
    ii.format = key.format;
    ii.extent = {desc.width, desc.height, 1};
    ii.mipLevels = 1;
    ii.arrayLayers = 1;
    ii.samples = VK_SAMPLE_COUNT_1_BIT;
    ii.tiling = VK_IMAGE_TILING_OPTIMAL;
    ii.usage = VK_IMAGE_USAGE_SAMPLED_BIT;
    ii.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    res = vk.vkCreateImage(r->device, &ii, nullptr, &i->image);
    if (res) return fail_vk(res, "vkCreateImage for decoder buffer");

    VkMemoryDedicatedAllocateInfo dedicated = {VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO};
    dedicated.image = i->image;
    VkImportAndroidHardwareBufferInfoANDROID import = {VK_STRUCTURE_TYPE_IMPORT_ANDROID_HARDWARE_BUFFER_INFO_ANDROID, &dedicated};
    import.buffer = buffer;
    VkMemoryAllocateInfo ai = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, &import};
    ai.allocationSize = props.allocationSize;
    ai.memoryTypeIndex = (uint32_t)__builtin_ctz(props.memoryTypeBits);
    res = vk.vkAllocateMemory(r->device, &ai, nullptr, &i->memory);
    if (res) return fail_vk(res, "importing decoder buffer memory");
    res = vk.vkBindImageMemory(r->device, i->image, i->memory, 0);
    if (res) return fail_vk(res, "vkBindImageMemory");

    VkSamplerYcbcrConversionInfo ci = {VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO, nullptr, c->conversion};
    VkImageViewCreateInfo vi = {VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, &ci};
    vi.image = i->image;
    vi.viewType = VK_IMAGE_VIEW_TYPE_2D;
    vi.format = key.format;
    vi.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    res = vk.vkCreateImageView(r->device, &vi, nullptr, &i->view);
    if (res) return fail_vk(res, "vkCreateImageView for decoder buffer");

    VkDescriptorSetAllocateInfo da = {VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
    da.descriptorPool = c->pool;
    da.descriptorSetCount = 1;
    da.pSetLayouts = &c->set_layout;
    res = vk.vkAllocateDescriptorSets(r->device, &da, &i->set);
    if (res) return i->set = VK_NULL_HANDLE, fail_vk(res, "vkAllocateDescriptorSets");
    VkDescriptorImageInfo image = {VK_NULL_HANDLE, i->view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
    VkWriteDescriptorSet write = {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET};
    write.dstSet = i->set;
    write.descriptorCount = 1;
    write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    write.pImageInfo = &image;
    vk.vkUpdateDescriptorSets(r->device, 1, &write, 0, nullptr);
    return HP_OK;
}

hp_result video_import(hp_renderer *r, AHardwareBuffer *buffer, int full_range, Import **out) {
    full_range = !!full_range;
    Import *found = nullptr;
    for (Import &i : r->imports)
        if (i.buffer == buffer) found = &i;
    if (found && found->full_range != full_range) { // the view is tied to the range
        r->vk.vkDeviceWaitIdle(r->device);
        import_destroy(r, found);
        found = nullptr;
    }
    if (!found) {
        Import *free_row = nullptr, *oldest = nullptr;
        for (Import &i : r->imports) {
            if (!i.buffer) free_row = &i;
            else if (i.last_used <= r->completed && (!oldest || i.last_used < oldest->last_used)) oldest = &i;
        }
        if (!free_row) { // at most FRAME_SLOTS rows are busy, so `oldest` exists
            import_destroy(r, oldest);
            free_row = oldest;
        }
        BufferDesc desc = {};
        platform_buffer_describe(buffer, &desc);
        if (!desc.width || !desc.height) return fail(HP_ERR_INVALID, "decoder buffer has no size");
        hp_result res = import_build(r, buffer, desc, full_range, free_row);
        if (res) return import_destroy(r, free_row), res;
        found = free_row;
    }
    Conversion *c = found->conv;
    if (!c->pipeline) {
        hp_result res = pipeline_create(r, r->video_frag, c->layout, &c->pipeline);
        if (res) return res;
    }
    *out = found;
    return HP_OK;
}

void video_trim(hp_renderer *r) {
    for (Import &i : r->imports)
        if (i.buffer && i.last_used <= r->completed && r->submitted - i.last_used > IMPORT_MAX_AGE) import_destroy(r, &i);
}

void video_destroy_pipelines(hp_renderer *r) {
    for (uint32_t i = 0; i < r->conversion_count; i++) {
        r->vk.vkDestroyPipeline(r->device, r->conversions[i].pipeline, nullptr);
        r->conversions[i].pipeline = VK_NULL_HANDLE;
    }
}

void video_destroy(hp_renderer *r) { drop_everything(r); }
