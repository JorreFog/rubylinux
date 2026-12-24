cmake_minimum_required(VERSION 3.22)
project(hdrlab CXX)
add_subdirectory(${CMAKE_CURRENT_SOURCE_DIR}/../../../../../../native/hdrpresent hdrpresent)
add_library(hdrlab SHARED jni.cpp)
target_link_libraries(hdrlab hdrpresent android vulkan)
# Android 15 and later can use 16 KiB memory pages.
target_link_options(hdrlab PRIVATE -Wl,-z,max-page-size=16384)
