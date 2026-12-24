cmake_minimum_required(VERSION 3.22)
project(hdrpresent CXX)

set(HDRPRESENT_SOURCES
    src/error.cpp src/pipeline.cpp src/platform_android.cpp src/renderer.cpp
    src/swapchain.cpp src/transform.cpp src/video.cpp src/vk_api.cpp)

if(ANDROID)
    add_library(hdrpresent STATIC ${HDRPRESENT_SOURCES})
    target_link_libraries(hdrpresent PUBLIC nativewindow android log dl)
else()
    # Host: the same sources with a simulated window system, driven by the tests.
    list(REMOVE_ITEM HDRPRESENT_SOURCES src/platform_android.cpp)
    add_library(hdrpresent STATIC ${HDRPRESENT_SOURCES} tests/fake_android.cpp)
    target_include_directories(hdrpresent PUBLIC tests src ${VULKAN_HEADERS})
    target_link_libraries(hdrpresent PUBLIC dl)
    add_executable(hdrpresent_tests tests/tests.cpp)
    target_link_libraries(hdrpresent_tests hdrpresent)
    add_executable(render_card tests/render_card.cpp)
    target_link_libraries(render_card hdrpresent)
    enable_testing()
    add_test(NAME hdrpresent COMMAND hdrpresent_tests)
endif()

target_compile_features(hdrpresent PUBLIC cxx_std_17)
target_include_directories(hdrpresent PUBLIC include PRIVATE src)
target_compile_options(hdrpresent PRIVATE -Wall -Wextra -Wno-missing-field-initializers -fno-exceptions -fno-rtti)
