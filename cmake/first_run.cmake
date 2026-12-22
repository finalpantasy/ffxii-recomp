# The first-run build (src/first_run): the translator, the compiler and the
# linker live inside ffxii_recomp.exe, which holds no game code itself.
enable_language(ASM)
set(_fr "${CMAKE_CURRENT_SOURCE_DIR}/src/first_run")
set(_llvm "${RECOMP_LLVM_ROOT}")

# The part of the game code module that is ours.
add_library(ffxii_code_glue OBJECT ${_fr}/code_glue.cpp ${_fr}/code_glue.S)
target_include_directories(ffxii_code_glue PRIVATE "${SWARC_DIR}/src")
target_compile_features(ffxii_code_glue PRIVATE cxx_std_20)
target_compile_options(ffxii_code_glue PRIVATE $<$<COMPILE_LANGUAGE:CXX>:-O2 -g0 -fno-strict-aliasing -ffp-contract=off
    -ftls-model=local-exec -fno-stack-protector -fno-use-cxa-atexit -fno-threadsafe-statics>)
set_source_files_properties(${_fr}/code_glue.S ${_fr}/code_table.S PROPERTIES OBJECT_DEPENDS ${_fr}/code_symbols.inc)

# The translator (SwARc recomp_lift) as a function. Objects, not an archive: its
# reader for Windows executables only registers itself when it is linked in.
file(GLOB _lifter "${SWARC_DIR}/tools/lifter_x86/*.cpp")
add_library(ffxii_translator OBJECT ${_lifter} "${SWARC_DIR}/platforms/win32/lifter/pe_reader.cpp")
set_source_files_properties("${SWARC_DIR}/tools/lifter_x86/main.cpp" PROPERTIES COMPILE_DEFINITIONS "main=ffxii_translate_main")
target_include_directories(ffxii_translator PRIVATE "${SWARC_DIR}/src" "${SWARC_DIR}/tools/lifter_x86" "${SWARC_DIR}/platforms/win32/src")
target_compile_features(ffxii_translator PRIVATE cxx_std_20)
target_link_libraries(ffxii_translator PUBLIC recomp_base Zydis)

# Clang and lld as a library. Only the X86 target is linked; llvm_targets.cpp
# and llvm_manifest.cpp stand in for the parts nothing here reaches (as objects,
# so the linker sees them before the archives that want them).
add_library(ffxii_compiler OBJECT ${_fr}/code_compiler.cpp ${_fr}/llvm_targets.cpp ${_fr}/llvm_manifest.cpp)
target_include_directories(ffxii_compiler SYSTEM PRIVATE "${_llvm}/include")
target_compile_features(ffxii_compiler PRIVATE cxx_std_20)
target_compile_options(ffxii_compiler PRIVATE -fno-rtti)
file(GLOB _clang "${_llvm}/lib/libclang*.a")
list(FILTER _clang EXCLUDE REGEX "\\.dll\\.a$")
execute_process(COMMAND "${_llvm}/bin/llvm-config" --link-static --libfiles x86codegen x86asmparser x86desc x86info lto coverage
    frontenddriver frontendhlsl frontendopenmp option windowsdriver libdriver debuginfopdb passes abi dtlto
    OUTPUT_VARIABLE _llvm_libs OUTPUT_STRIP_TRAILING_WHITESPACE COMMAND_ERROR_IS_FATAL ANY)
string(REPLACE "\\" "/" _llvm_libs "${_llvm_libs}")
separate_arguments(_llvm_libs)
list(FILTER _llvm_libs EXCLUDE REGEX "WindowsManifest")
target_link_libraries(ffxii_compiler PUBLIC -Wl,--start-group ${_clang} "${_llvm}/lib/liblldCOFF.a" "${_llvm}/lib/liblldCommon.a"
    ${_llvm_libs} "${_llvm}/lib/libzstd.a" "${_llvm}/lib/libz.a" -Wl,--end-group ole32 uuid psapi shell32 advapi32 version ws2_32 ntdll)

# What the build unpacks: our symbol maps, the headers and the glue objects.
file(GLOB _clang_inc "${_llvm}/lib/clang/*/include")
set(_payload)
foreach(f functions.tsv jumptables.tsv exports.tsv lifter.manifest)
    list(APPEND _payload "maps/${f}=${CMAKE_CURRENT_SOURCE_DIR}/analysis/maps/${f}")
endforeach()
foreach(f lifted lifted_nf lifted_xmmclean crt_math ctx mmx sse sse_quiet x87)
    list(APPEND _payload "include/x86/${f}.h=${SWARC_DIR}/src/x86/${f}.h")
endforeach()
file(GLOB _std RELATIVE ${_fr}/std ${_fr}/std/*)
foreach(f ${_std})
    list(APPEND _payload "include/std/${f}=${_fr}/std/${f}")
endforeach()
foreach(f emmintrin xmmintrin mmintrin)
    list(APPEND _payload "include/std/${f}.h=${_clang_inc}/${f}.h")
endforeach()
set(_deps ${_payload})
list(TRANSFORM _deps REPLACE "^[^=]+=" "")
file(GLOB _lifter_all "${SWARC_DIR}/tools/lifter_x86/*.cpp" "${SWARC_DIR}/tools/lifter_x86/*.h")
set(_ids ${_lifter_all} ${_fr}/code_glue.cpp ${_fr}/code_glue.S ${_fr}/code_symbols.inc ${_fr}/code_module_abi.h ${_fr}/code_compiler.cpp)
set(FFXII_PAYLOAD "${CMAKE_CURRENT_BINARY_DIR}/payload.S")
list(JOIN _payload "|" _payload_arg)
list(JOIN _ids "|" _ids_arg)
set(_glue "$<TARGET_OBJECTS:ffxii_code_glue>")
add_custom_command(OUTPUT "${FFXII_PAYLOAD}" "${CMAKE_CURRENT_BINARY_DIR}/code_id.cpp"
    COMMAND ${CMAKE_COMMAND} "-DOUT=${FFXII_PAYLOAD}" "-DIDFILES=${_ids_arg}"
        "-DFILES=${_payload_arg}|glue/cpp=$<LIST:GET,${_glue},0>|glue/slots=$<LIST:GET,${_glue},1>" -P "${CMAKE_CURRENT_SOURCE_DIR}/cmake/payload.cmake"
    DEPENDS cmake/payload.cmake ${_deps} ${_ids} ffxii_code_glue ${_glue} VERBATIM)
set_source_files_properties("${FFXII_PAYLOAD}" PROPERTIES OBJECT_DEPENDS "${FFXII_PAYLOAD}")

# For development: the same module from an existing translation in
# FFXII_GENERATED_DIR, recompiling only what changed (tools/relift.sh).
# Never part of a release.
if(EXISTS "${FFXII_GENERATED_DIR}/table.cpp")
    file(GLOB _gen "${FFXII_GENERATED_DIR}/*.cpp")
    add_library(ffxii_lifted OBJECT EXCLUDE_FROM_ALL ${_gen} "${CMAKE_CURRENT_BINARY_DIR}/code_id.cpp")
    target_include_directories(ffxii_lifted PRIVATE "${SWARC_DIR}/src")
    target_compile_features(ffxii_lifted PRIVATE cxx_std_20)
    # Without the SLP vectorizer: MSYS2 clang 23's crashes on many lifted
    # functions once XMM registers live in locals.
    target_compile_options(ffxii_lifted PRIVATE -O2 -g0 -fno-strict-aliasing -fnon-call-exceptions
        ${RECOMP_X87_FP_FLAGS} ${RECOMP_FAULT_FRAME_FLAGS} -fno-slp-vectorize)
    file(GENERATE OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/ffxii_code.rsp"
        CONTENT "$<JOIN:$<TARGET_OBJECTS:ffxii_code_glue>,\n>\n$<JOIN:$<TARGET_OBJECTS:ffxii_lifted>,\n>\n")
    add_custom_target(ffxii_code
        COMMAND "${_llvm}/bin/lld-link" -lldmingw -dll -nodefaultlib -noimplib -machine:x64 -entry:DllMain
            -export:ffxii_code_module "-out:${CMAKE_CURRENT_BINARY_DIR}/bin/ffxii_code.dll" "@${CMAKE_CURRENT_BINARY_DIR}/ffxii_code.rsp"
        DEPENDS ffxii_lifted ffxii_code_glue $<TARGET_OBJECTS:ffxii_lifted> VERBATIM)
endif()
