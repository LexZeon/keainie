; SPDX-License-Identifier: MIT
; tables.py 写出来的，别手改
target datalayout = "e-m:e-p:32:32-i1:32-i8:32-i16:32-i32:32-i64:64-f16:32-f32:32-f64:64-n8:16:32:64"
target triple = "dxil-ms-dx"

%dx.types.Handle = type { i8* }
%dx.types.ResRet.i32 = type { i32, i32, i32, i32, i32 }
%dx.types.twoi32 = type { i32, i32 }
%dx.types.i32c = type { i32, i1 }
%struct.ByteAddressBuffer = type { i32 }
%struct.RWByteAddressBuffer = type { i32 }

define void @main() {
  %near = alloca [78 x i32], align 4
  %ints = alloca [128 x i32], align 4
  %twice = alloca [128 x i32], align 4
  %mixed = alloca [128 x i32], align 4
  %later = alloca [128 x i32], align 4
  %again = alloca [100 x i32], align 4
  %half = alloca [128 x i32], align 4
  %floats = alloca [90 x float], align 4
  %1 = call %dx.types.Handle @dx.op.createHandle(i32 57, i8 1, i32 0, i32 0, i1 false)  ; CreateHandle(resourceClass,rangeId,index,nonUniformIndex)
  %2 = call %dx.types.Handle @dx.op.createHandle(i32 57, i8 0, i32 0, i32 0, i1 false)  ; CreateHandle(resourceClass,rangeId,index,nonUniformIndex)
  %3 = call i32 @dx.op.threadId.i32(i32 93, i32 0)  ; ThreadId(component)
  %4 = shl i32 %3, 4
  %5 = call %dx.types.ResRet.i32 @dx.op.bufferLoad.i32(i32 68, %dx.types.Handle %2, i32 %4, i32 undef)  ; BufferLoad(srv,index,wot)
  %i = extractvalue %dx.types.ResRet.i32 %5, 0
  %y = extractvalue %dx.types.ResRet.i32 %5, 1
  %z = extractvalue %dx.types.ResRet.i32 %5, 2
  %w = extractvalue %dx.types.ResRet.i32 %5, 3
  %near_0 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 0
  store i32 -1, i32* %near_0, align 4
  %near_1 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 1
  store i32 -1, i32* %near_1, align 4
  %near_2 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 2
  store i32 -1, i32* %near_2, align 4
  %near_3 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 3
  store i32 -1, i32* %near_3, align 4
  %near_4 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 4
  store i32 -1, i32* %near_4, align 4
  %near_5 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 5
  store i32 0, i32* %near_5, align 4
  %near_6 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 6
  store i32 -1, i32* %near_6, align 4
  %near_7 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 7
  store i32 -1, i32* %near_7, align 4
  %near_8 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 8
  store i32 1, i32* %near_8, align 4
  %near_9 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 9
  store i32 -1, i32* %near_9, align 4
  %near_10 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 10
  store i32 0, i32* %near_10, align 4
  %near_11 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 11
  store i32 -1, i32* %near_11, align 4
  %near_12 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 12
  store i32 -1, i32* %near_12, align 4
  %near_13 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 13
  store i32 0, i32* %near_13, align 4
  %near_14 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 14
  store i32 0, i32* %near_14, align 4
  %near_15 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 15
  store i32 -1, i32* %near_15, align 4
  %near_16 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 16
  store i32 0, i32* %near_16, align 4
  %near_17 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 17
  store i32 1, i32* %near_17, align 4
  %near_18 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 18
  store i32 -1, i32* %near_18, align 4
  %near_19 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 19
  store i32 1, i32* %near_19, align 4
  %near_20 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 20
  store i32 -1, i32* %near_20, align 4
  %near_21 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 21
  store i32 -1, i32* %near_21, align 4
  %near_22 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 22
  store i32 1, i32* %near_22, align 4
  %near_23 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 23
  store i32 0, i32* %near_23, align 4
  %near_24 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 24
  store i32 -1, i32* %near_24, align 4
  %near_25 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 25
  store i32 1, i32* %near_25, align 4
  %near_26 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 26
  store i32 1, i32* %near_26, align 4
  %near_27 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 27
  store i32 0, i32* %near_27, align 4
  %near_28 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 28
  store i32 -1, i32* %near_28, align 4
  %near_29 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 29
  store i32 -1, i32* %near_29, align 4
  %near_30 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 30
  store i32 0, i32* %near_30, align 4
  %near_31 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 31
  store i32 -1, i32* %near_31, align 4
  %near_32 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 32
  store i32 0, i32* %near_32, align 4
  %near_33 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 33
  store i32 0, i32* %near_33, align 4
  %near_34 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 34
  store i32 -1, i32* %near_34, align 4
  %near_35 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 35
  store i32 1, i32* %near_35, align 4
  %near_36 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 36
  store i32 0, i32* %near_36, align 4
  %near_37 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 37
  store i32 0, i32* %near_37, align 4
  %near_38 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 38
  store i32 -1, i32* %near_38, align 4
  %near_39 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 39
  store i32 0, i32* %near_39, align 4
  %near_40 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 40
  store i32 0, i32* %near_40, align 4
  %near_41 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 41
  store i32 1, i32* %near_41, align 4
  %near_42 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 42
  store i32 0, i32* %near_42, align 4
  %near_43 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 43
  store i32 1, i32* %near_43, align 4
  %near_44 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 44
  store i32 -1, i32* %near_44, align 4
  %near_45 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 45
  store i32 0, i32* %near_45, align 4
  %near_46 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 46
  store i32 1, i32* %near_46, align 4
  %near_47 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 47
  store i32 0, i32* %near_47, align 4
  %near_48 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 48
  store i32 0, i32* %near_48, align 4
  %near_49 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 49
  store i32 1, i32* %near_49, align 4
  %near_50 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 50
  store i32 1, i32* %near_50, align 4
  %near_51 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 51
  store i32 1, i32* %near_51, align 4
  %near_52 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 52
  store i32 -1, i32* %near_52, align 4
  %near_53 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 53
  store i32 -1, i32* %near_53, align 4
  %near_54 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 54
  store i32 1, i32* %near_54, align 4
  %near_55 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 55
  store i32 -1, i32* %near_55, align 4
  %near_56 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 56
  store i32 0, i32* %near_56, align 4
  %near_57 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 57
  store i32 1, i32* %near_57, align 4
  %near_58 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 58
  store i32 -1, i32* %near_58, align 4
  %near_59 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 59
  store i32 1, i32* %near_59, align 4
  %near_60 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 60
  store i32 1, i32* %near_60, align 4
  %near_61 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 61
  store i32 0, i32* %near_61, align 4
  %near_62 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 62
  store i32 -1, i32* %near_62, align 4
  %near_63 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 63
  store i32 1, i32* %near_63, align 4
  %near_64 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 64
  store i32 0, i32* %near_64, align 4
  %near_65 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 65
  store i32 0, i32* %near_65, align 4
  %near_66 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 66
  store i32 1, i32* %near_66, align 4
  %near_67 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 67
  store i32 0, i32* %near_67, align 4
  %near_68 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 68
  store i32 1, i32* %near_68, align 4
  %near_69 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 69
  store i32 1, i32* %near_69, align 4
  %near_70 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 70
  store i32 1, i32* %near_70, align 4
  %near_71 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 71
  store i32 -1, i32* %near_71, align 4
  %near_72 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 72
  store i32 1, i32* %near_72, align 4
  %near_73 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 73
  store i32 1, i32* %near_73, align 4
  %near_74 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 74
  store i32 0, i32* %near_74, align 4
  %near_75 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 75
  store i32 1, i32* %near_75, align 4
  %near_76 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 76
  store i32 1, i32* %near_76, align 4
  %near_77 = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 77
  store i32 1, i32* %near_77, align 4
  %ints_0 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 0
  store i32 -8, i32* %ints_0, align 4
  %twice_0 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 0
  store i32 -7, i32* %twice_0, align 4
  %mixed_0 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 0
  store i32 0, i32* %mixed_0, align 4
  %later_0 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 0
  store i32 -5, i32* %later_0, align 4
  %again_0 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 0
  store i32 -4, i32* %again_0, align 4
  %half_0 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 0
  store i32 0, i32* %half_0, align 4
  %ints_1 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 1
  store i32 8, i32* %ints_1, align 4
  %twice_1 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 1
  store i32 9, i32* %twice_1, align 4
  %mixed_1 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 1
  store i32 0, i32* %mixed_1, align 4
  %later_1 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 1
  store i32 -8, i32* %later_1, align 4
  %again_1 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 1
  store i32 -7, i32* %again_1, align 4
  %half_1 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 1
  store i32 0, i32* %half_1, align 4
  %ints_2 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 2
  store i32 7, i32* %ints_2, align 4
  %twice_2 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 2
  store i32 0, i32* %twice_2, align 4
  %mixed_2 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 2
  store i32 9, i32* %mixed_2, align 4
  %later_2 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 2
  store i32 -9, i32* %later_2, align 4
  %again_2 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 2
  store i32 0, i32* %again_2, align 4
  %half_2 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 2
  store i32 -7, i32* %half_2, align 4
  %ints_3 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 3
  store i32 8, i32* %ints_3, align 4
  %twice_3 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 3
  store i32 9, i32* %twice_3, align 4
  %mixed_3 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 3
  store i32 0, i32* %mixed_3, align 4
  %later_3 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 3
  store i32 -8, i32* %later_3, align 4
  %again_3 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 3
  store i32 -7, i32* %again_3, align 4
  %half_3 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 3
  store i32 0, i32* %half_3, align 4
  %ints_4 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 4
  store i32 -2, i32* %ints_4, align 4
  %twice_4 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 4
  store i32 0, i32* %twice_4, align 4
  %mixed_4 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 4
  store i32 0, i32* %mixed_4, align 4
  %later_4 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 4
  store i32 1, i32* %later_4, align 4
  %again_4 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 4
  store i32 0, i32* %again_4, align 4
  %half_4 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 4
  store i32 3, i32* %half_4, align 4
  %ints_5 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 5
  store i32 0, i32* %ints_5, align 4
  %twice_5 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 5
  store i32 4, i32* %twice_5, align 4
  %mixed_5 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 5
  store i32 5, i32* %mixed_5, align 4
  %later_5 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 5
  store i32 0, i32* %later_5, align 4
  %again_5 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 5
  store i32 7, i32* %again_5, align 4
  %half_5 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 5
  store i32 8, i32* %half_5, align 4
  %ints_6 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 6
  store i32 0, i32* %ints_6, align 4
  %twice_6 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 6
  store i32 -2, i32* %twice_6, align 4
  %mixed_6 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 6
  store i32 -1, i32* %mixed_6, align 4
  %later_6 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 6
  store i32 0, i32* %later_6, align 4
  %again_6 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 6
  store i32 1, i32* %again_6, align 4
  %half_6 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 6
  store i32 2, i32* %half_6, align 4
  %ints_7 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 7
  store i32 -7, i32* %ints_7, align 4
  %twice_7 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 7
  store i32 -6, i32* %twice_7, align 4
  %mixed_7 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 7
  store i32 0, i32* %mixed_7, align 4
  %later_7 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 7
  store i32 -4, i32* %later_7, align 4
  %again_7 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 7
  store i32 -3, i32* %again_7, align 4
  %half_7 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 7
  store i32 0, i32* %half_7, align 4
  %ints_8 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 8
  store i32 0, i32* %ints_8, align 4
  %twice_8 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 8
  store i32 -8, i32* %twice_8, align 4
  %mixed_8 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 8
  store i32 -7, i32* %mixed_8, align 4
  %later_8 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 8
  store i32 0, i32* %later_8, align 4
  %again_8 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 8
  store i32 -5, i32* %again_8, align 4
  %half_8 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 8
  store i32 -4, i32* %half_8, align 4
  %ints_9 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 9
  store i32 -3, i32* %ints_9, align 4
  %twice_9 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 9
  store i32 -2, i32* %twice_9, align 4
  %mixed_9 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 9
  store i32 0, i32* %mixed_9, align 4
  %later_9 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 9
  store i32 0, i32* %later_9, align 4
  %again_9 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 9
  store i32 1, i32* %again_9, align 4
  %half_9 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 9
  store i32 0, i32* %half_9, align 4
  %ints_10 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 10
  store i32 -1, i32* %ints_10, align 4
  %twice_10 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 10
  store i32 0, i32* %twice_10, align 4
  %mixed_10 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 10
  store i32 1, i32* %mixed_10, align 4
  %later_10 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 10
  store i32 2, i32* %later_10, align 4
  %again_10 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 10
  store i32 0, i32* %again_10, align 4
  %half_10 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 10
  store i32 4, i32* %half_10, align 4
  %ints_11 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 11
  store i32 9, i32* %ints_11, align 4
  %twice_11 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 11
  store i32 0, i32* %twice_11, align 4
  %mixed_11 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 11
  store i32 -8, i32* %mixed_11, align 4
  %later_11 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 11
  store i32 -7, i32* %later_11, align 4
  %again_11 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 11
  store i32 0, i32* %again_11, align 4
  %half_11 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 11
  store i32 -5, i32* %half_11, align 4
  %ints_12 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 12
  store i32 0, i32* %ints_12, align 4
  %twice_12 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 12
  store i32 3, i32* %twice_12, align 4
  %mixed_12 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 12
  store i32 4, i32* %mixed_12, align 4
  %later_12 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 12
  store i32 0, i32* %later_12, align 4
  %again_12 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 12
  store i32 6, i32* %again_12, align 4
  %half_12 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 12
  store i32 7, i32* %half_12, align 4
  %ints_13 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 13
  store i32 -3, i32* %ints_13, align 4
  %twice_13 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 13
  store i32 0, i32* %twice_13, align 4
  %mixed_13 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 13
  store i32 -1, i32* %mixed_13, align 4
  %later_13 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 13
  store i32 0, i32* %later_13, align 4
  %again_13 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 13
  store i32 0, i32* %again_13, align 4
  %half_13 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 13
  store i32 2, i32* %half_13, align 4
  %ints_14 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 14
  store i32 -6, i32* %ints_14, align 4
  %twice_14 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 14
  store i32 0, i32* %twice_14, align 4
  %mixed_14 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 14
  store i32 -4, i32* %mixed_14, align 4
  %later_14 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 14
  store i32 -3, i32* %later_14, align 4
  %again_14 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 14
  store i32 0, i32* %again_14, align 4
  %half_14 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 14
  store i32 -1, i32* %half_14, align 4
  %ints_15 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 15
  store i32 0, i32* %ints_15, align 4
  %twice_15 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 15
  store i32 -6, i32* %twice_15, align 4
  %mixed_15 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 15
  store i32 -5, i32* %mixed_15, align 4
  %later_15 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 15
  store i32 0, i32* %later_15, align 4
  %again_15 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 15
  store i32 -3, i32* %again_15, align 4
  %half_15 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 15
  store i32 -2, i32* %half_15, align 4
  %ints_16 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 16
  store i32 -6, i32* %ints_16, align 4
  %twice_16 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 16
  store i32 0, i32* %twice_16, align 4
  %mixed_16 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 16
  store i32 -4, i32* %mixed_16, align 4
  %later_16 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 16
  store i32 -3, i32* %later_16, align 4
  %again_16 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 16
  store i32 0, i32* %again_16, align 4
  %half_16 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 16
  store i32 -1, i32* %half_16, align 4
  %ints_17 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 17
  store i32 0, i32* %ints_17, align 4
  %twice_17 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 17
  store i32 4, i32* %twice_17, align 4
  %mixed_17 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 17
  store i32 5, i32* %mixed_17, align 4
  %later_17 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 17
  store i32 0, i32* %later_17, align 4
  %again_17 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 17
  store i32 7, i32* %again_17, align 4
  %half_17 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 17
  store i32 8, i32* %half_17, align 4
  %ints_18 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 18
  store i32 8, i32* %ints_18, align 4
  %twice_18 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 18
  store i32 9, i32* %twice_18, align 4
  %mixed_18 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 18
  store i32 0, i32* %mixed_18, align 4
  %later_18 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 18
  store i32 -8, i32* %later_18, align 4
  %again_18 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 18
  store i32 -7, i32* %again_18, align 4
  %half_18 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 18
  store i32 0, i32* %half_18, align 4
  %ints_19 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 19
  store i32 2, i32* %ints_19, align 4
  %twice_19 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 19
  store i32 3, i32* %twice_19, align 4
  %mixed_19 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 19
  store i32 0, i32* %mixed_19, align 4
  %later_19 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 19
  store i32 5, i32* %later_19, align 4
  %again_19 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 19
  store i32 6, i32* %again_19, align 4
  %half_19 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 19
  store i32 0, i32* %half_19, align 4
  %ints_20 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 20
  store i32 -2, i32* %ints_20, align 4
  %twice_20 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 20
  store i32 0, i32* %twice_20, align 4
  %mixed_20 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 20
  store i32 0, i32* %mixed_20, align 4
  %later_20 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 20
  store i32 1, i32* %later_20, align 4
  %again_20 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 20
  store i32 0, i32* %again_20, align 4
  %half_20 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 20
  store i32 3, i32* %half_20, align 4
  %ints_21 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 21
  store i32 -4, i32* %ints_21, align 4
  %twice_21 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 21
  store i32 -3, i32* %twice_21, align 4
  %mixed_21 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 21
  store i32 0, i32* %mixed_21, align 4
  %later_21 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 21
  store i32 -1, i32* %later_21, align 4
  %again_21 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 21
  store i32 0, i32* %again_21, align 4
  %half_21 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 21
  store i32 0, i32* %half_21, align 4
  %ints_22 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 22
  store i32 2, i32* %ints_22, align 4
  %twice_22 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 22
  store i32 0, i32* %twice_22, align 4
  %mixed_22 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 22
  store i32 4, i32* %mixed_22, align 4
  %later_22 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 22
  store i32 5, i32* %later_22, align 4
  %again_22 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 22
  store i32 0, i32* %again_22, align 4
  %half_22 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 22
  store i32 7, i32* %half_22, align 4
  %ints_23 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 23
  store i32 0, i32* %ints_23, align 4
  %twice_23 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 23
  store i32 5, i32* %twice_23, align 4
  %mixed_23 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 23
  store i32 6, i32* %mixed_23, align 4
  %later_23 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 23
  store i32 0, i32* %later_23, align 4
  %again_23 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 23
  store i32 8, i32* %again_23, align 4
  %half_23 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 23
  store i32 9, i32* %half_23, align 4
  %ints_24 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 24
  store i32 0, i32* %ints_24, align 4
  %twice_24 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 24
  store i32 -4, i32* %twice_24, align 4
  %mixed_24 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 24
  store i32 -3, i32* %mixed_24, align 4
  %later_24 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 24
  store i32 0, i32* %later_24, align 4
  %again_24 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 24
  store i32 -1, i32* %again_24, align 4
  %half_24 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 24
  store i32 0, i32* %half_24, align 4
  %ints_25 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 25
  store i32 7, i32* %ints_25, align 4
  %twice_25 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 25
  store i32 8, i32* %twice_25, align 4
  %mixed_25 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 25
  store i32 0, i32* %mixed_25, align 4
  %later_25 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 25
  store i32 -9, i32* %later_25, align 4
  %again_25 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 25
  store i32 -8, i32* %again_25, align 4
  %half_25 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 25
  store i32 0, i32* %half_25, align 4
  %ints_26 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 26
  store i32 0, i32* %ints_26, align 4
  %twice_26 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 26
  store i32 3, i32* %twice_26, align 4
  %mixed_26 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 26
  store i32 4, i32* %mixed_26, align 4
  %later_26 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 26
  store i32 0, i32* %later_26, align 4
  %again_26 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 26
  store i32 6, i32* %again_26, align 4
  %half_26 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 26
  store i32 7, i32* %half_26, align 4
  %ints_27 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 27
  store i32 0, i32* %ints_27, align 4
  %twice_27 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 27
  store i32 0, i32* %twice_27, align 4
  %mixed_27 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 27
  store i32 1, i32* %mixed_27, align 4
  %later_27 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 27
  store i32 0, i32* %later_27, align 4
  %again_27 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 27
  store i32 3, i32* %again_27, align 4
  %half_27 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 27
  store i32 4, i32* %half_27, align 4
  %ints_28 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 28
  store i32 -2, i32* %ints_28, align 4
  %twice_28 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 28
  store i32 -1, i32* %twice_28, align 4
  %mixed_28 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 28
  store i32 0, i32* %mixed_28, align 4
  %later_28 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 28
  store i32 1, i32* %later_28, align 4
  %again_28 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 28
  store i32 2, i32* %again_28, align 4
  %half_28 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 28
  store i32 0, i32* %half_28, align 4
  %ints_29 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 29
  store i32 0, i32* %ints_29, align 4
  %twice_29 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 29
  store i32 0, i32* %twice_29, align 4
  %mixed_29 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 29
  store i32 1, i32* %mixed_29, align 4
  %later_29 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 29
  store i32 0, i32* %later_29, align 4
  %again_29 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 29
  store i32 3, i32* %again_29, align 4
  %half_29 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 29
  store i32 4, i32* %half_29, align 4
  %ints_30 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 30
  store i32 8, i32* %ints_30, align 4
  %twice_30 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 30
  store i32 9, i32* %twice_30, align 4
  %mixed_30 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 30
  store i32 0, i32* %mixed_30, align 4
  %later_30 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 30
  store i32 -8, i32* %later_30, align 4
  %again_30 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 30
  store i32 -7, i32* %again_30, align 4
  %half_30 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 30
  store i32 0, i32* %half_30, align 4
  %ints_31 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 31
  store i32 -6, i32* %ints_31, align 4
  %twice_31 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 31
  store i32 0, i32* %twice_31, align 4
  %mixed_31 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 31
  store i32 -4, i32* %mixed_31, align 4
  %later_31 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 31
  store i32 -3, i32* %later_31, align 4
  %again_31 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 31
  store i32 0, i32* %again_31, align 4
  %half_31 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 31
  store i32 -1, i32* %half_31, align 4
  %ints_32 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 32
  store i32 7, i32* %ints_32, align 4
  %twice_32 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 32
  store i32 0, i32* %twice_32, align 4
  %mixed_32 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 32
  store i32 9, i32* %mixed_32, align 4
  %later_32 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 32
  store i32 -9, i32* %later_32, align 4
  %again_32 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 32
  store i32 0, i32* %again_32, align 4
  %half_32 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 32
  store i32 -7, i32* %half_32, align 4
  %ints_33 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 33
  store i32 0, i32* %ints_33, align 4
  %twice_33 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 33
  store i32 4, i32* %twice_33, align 4
  %mixed_33 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 33
  store i32 5, i32* %mixed_33, align 4
  %later_33 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 33
  store i32 0, i32* %later_33, align 4
  %again_33 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 33
  store i32 7, i32* %again_33, align 4
  %half_33 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 33
  store i32 8, i32* %half_33, align 4
  %ints_34 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 34
  store i32 1, i32* %ints_34, align 4
  %twice_34 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 34
  store i32 0, i32* %twice_34, align 4
  %mixed_34 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 34
  store i32 3, i32* %mixed_34, align 4
  %later_34 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 34
  store i32 4, i32* %later_34, align 4
  %again_34 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 34
  store i32 0, i32* %again_34, align 4
  %half_34 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 34
  store i32 6, i32* %half_34, align 4
  %ints_35 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 35
  store i32 0, i32* %ints_35, align 4
  %twice_35 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 35
  store i32 8, i32* %twice_35, align 4
  %mixed_35 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 35
  store i32 9, i32* %mixed_35, align 4
  %later_35 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 35
  store i32 0, i32* %later_35, align 4
  %again_35 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 35
  store i32 -8, i32* %again_35, align 4
  %half_35 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 35
  store i32 -7, i32* %half_35, align 4
  %ints_36 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 36
  store i32 9, i32* %ints_36, align 4
  %twice_36 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 36
  store i32 -9, i32* %twice_36, align 4
  %mixed_36 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 36
  store i32 0, i32* %mixed_36, align 4
  %later_36 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 36
  store i32 -7, i32* %later_36, align 4
  %again_36 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 36
  store i32 -6, i32* %again_36, align 4
  %half_36 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 36
  store i32 0, i32* %half_36, align 4
  %ints_37 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 37
  store i32 0, i32* %ints_37, align 4
  %twice_37 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 37
  store i32 1, i32* %twice_37, align 4
  %mixed_37 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 37
  store i32 0, i32* %mixed_37, align 4
  %later_37 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 37
  store i32 3, i32* %later_37, align 4
  %again_37 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 37
  store i32 4, i32* %again_37, align 4
  %half_37 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 37
  store i32 0, i32* %half_37, align 4
  %ints_38 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 38
  store i32 -7, i32* %ints_38, align 4
  %twice_38 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 38
  store i32 0, i32* %twice_38, align 4
  %mixed_38 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 38
  store i32 -5, i32* %mixed_38, align 4
  %later_38 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 38
  store i32 -4, i32* %later_38, align 4
  %again_38 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 38
  store i32 0, i32* %again_38, align 4
  %half_38 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 38
  store i32 -2, i32* %half_38, align 4
  %ints_39 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 39
  store i32 7, i32* %ints_39, align 4
  %twice_39 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 39
  store i32 8, i32* %twice_39, align 4
  %mixed_39 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 39
  store i32 0, i32* %mixed_39, align 4
  %later_39 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 39
  store i32 -9, i32* %later_39, align 4
  %again_39 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 39
  store i32 -8, i32* %again_39, align 4
  %half_39 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 39
  store i32 0, i32* %half_39, align 4
  %ints_40 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 40
  store i32 4, i32* %ints_40, align 4
  %twice_40 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 40
  store i32 5, i32* %twice_40, align 4
  %mixed_40 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 40
  store i32 %y, i32* %mixed_40, align 4
  %later_40 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 40
  store i32 7, i32* %later_40, align 4
  %again_40 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 40
  store i32 8, i32* %again_40, align 4
  %half_40 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 40
  store i32 0, i32* %half_40, align 4
  %ints_41 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 41
  store i32 3, i32* %ints_41, align 4
  %twice_41 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 41
  store i32 0, i32* %twice_41, align 4
  %mixed_41 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 41
  store i32 %y, i32* %mixed_41, align 4
  %later_41 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 41
  store i32 6, i32* %later_41, align 4
  %again_41 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 41
  store i32 0, i32* %again_41, align 4
  %half_41 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 41
  store i32 8, i32* %half_41, align 4
  %ints_42 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 42
  store i32 4, i32* %ints_42, align 4
  %twice_42 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 42
  store i32 5, i32* %twice_42, align 4
  %mixed_42 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 42
  store i32 0, i32* %mixed_42, align 4
  %later_42 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 42
  store i32 7, i32* %later_42, align 4
  %again_42 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 42
  store i32 8, i32* %again_42, align 4
  %half_42 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 42
  store i32 0, i32* %half_42, align 4
  %ints_43 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 43
  store i32 -6, i32* %ints_43, align 4
  %twice_43 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 43
  store i32 0, i32* %twice_43, align 4
  %mixed_43 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 43
  store i32 -4, i32* %mixed_43, align 4
  %later_43 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 43
  store i32 -3, i32* %later_43, align 4
  %again_43 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 43
  store i32 0, i32* %again_43, align 4
  %half_43 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 43
  store i32 -1, i32* %half_43, align 4
  %ints_44 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 44
  store i32 0, i32* %ints_44, align 4
  %twice_44 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 44
  store i32 0, i32* %twice_44, align 4
  %mixed_44 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 44
  store i32 1, i32* %mixed_44, align 4
  %later_44 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 44
  store i32 0, i32* %later_44, align 4
  %again_44 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 44
  store i32 3, i32* %again_44, align 4
  %half_44 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 44
  store i32 4, i32* %half_44, align 4
  %ints_45 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 45
  store i32 0, i32* %ints_45, align 4
  %twice_45 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 45
  store i32 -6, i32* %twice_45, align 4
  %mixed_45 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 45
  store i32 -5, i32* %mixed_45, align 4
  %later_45 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 45
  store i32 0, i32* %later_45, align 4
  %again_45 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 45
  store i32 -3, i32* %again_45, align 4
  %half_45 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 45
  store i32 -2, i32* %half_45, align 4
  %ints_46 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 46
  store i32 8, i32* %ints_46, align 4
  %twice_46 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 46
  store i32 9, i32* %twice_46, align 4
  %mixed_46 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 46
  store i32 0, i32* %mixed_46, align 4
  %later_46 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 46
  store i32 -8, i32* %later_46, align 4
  %again_46 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 46
  store i32 -7, i32* %again_46, align 4
  %half_46 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 46
  store i32 0, i32* %half_46, align 4
  %ints_47 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 47
  store i32 0, i32* %ints_47, align 4
  %twice_47 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 47
  store i32 7, i32* %twice_47, align 4
  %mixed_47 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 47
  store i32 8, i32* %mixed_47, align 4
  %later_47 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 47
  store i32 0, i32* %later_47, align 4
  %again_47 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 47
  store i32 -9, i32* %again_47, align 4
  %half_47 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 47
  store i32 0, i32* %half_47, align 4
  %ints_48 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 48
  store i32 -7, i32* %ints_48, align 4
  %twice_48 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 48
  store i32 -6, i32* %twice_48, align 4
  %mixed_48 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 48
  store i32 0, i32* %mixed_48, align 4
  %later_48 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 48
  store i32 -4, i32* %later_48, align 4
  %again_48 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 48
  store i32 -3, i32* %again_48, align 4
  %half_48 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 48
  store i32 3, i32* %half_48, align 4
  %ints_49 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 49
  store i32 -5, i32* %ints_49, align 4
  %twice_49 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 49
  store i32 0, i32* %twice_49, align 4
  %mixed_49 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 49
  store i32 -3, i32* %mixed_49, align 4
  %later_49 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 49
  store i32 -2, i32* %later_49, align 4
  %again_49 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 49
  store i32 0, i32* %again_49, align 4
  %half_49 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 49
  store i32 5, i32* %half_49, align 4
  %ints_50 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 50
  store i32 5, i32* %ints_50, align 4
  %twice_50 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 50
  store i32 0, i32* %twice_50, align 4
  %mixed_50 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 50
  store i32 7, i32* %mixed_50, align 4
  %later_50 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 50
  store i32 8, i32* %later_50, align 4
  %again_50 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 50
  store i32 0, i32* %again_50, align 4
  %half_50 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 50
  store i32 -4, i32* %half_50, align 4
  %ints_51 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 51
  store i32 0, i32* %ints_51, align 4
  %twice_51 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 51
  store i32 -1, i32* %twice_51, align 4
  %mixed_51 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 51
  store i32 0, i32* %mixed_51, align 4
  %later_51 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 51
  store i32 0, i32* %later_51, align 4
  %again_51 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 51
  store i32 2, i32* %again_51, align 4
  %half_51 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 51
  store i32 0, i32* %half_51, align 4
  %ints_52 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 52
  store i32 -7, i32* %ints_52, align 4
  %twice_52 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 52
  store i32 0, i32* %twice_52, align 4
  %mixed_52 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 52
  store i32 -5, i32* %mixed_52, align 4
  %later_52 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 52
  store i32 -4, i32* %later_52, align 4
  %again_52 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 52
  store i32 0, i32* %again_52, align 4
  %half_52 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 52
  store i32 3, i32* %half_52, align 4
  %ints_53 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 53
  store i32 9, i32* %ints_53, align 4
  %twice_53 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 53
  store i32 0, i32* %twice_53, align 4
  %mixed_53 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 53
  store i32 -8, i32* %mixed_53, align 4
  %later_53 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 53
  store i32 -7, i32* %later_53, align 4
  %again_53 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 53
  store i32 0, i32* %again_53, align 4
  %half_53 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 53
  store i32 0, i32* %half_53, align 4
  %ints_54 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 54
  store i32 0, i32* %ints_54, align 4
  %twice_54 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 54
  store i32 9, i32* %twice_54, align 4
  %mixed_54 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 54
  store i32 -9, i32* %mixed_54, align 4
  %later_54 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 54
  store i32 0, i32* %later_54, align 4
  %again_54 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 54
  store i32 -7, i32* %again_54, align 4
  %half_54 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 54
  store i32 0, i32* %half_54, align 4
  %ints_55 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 55
  store i32 9, i32* %ints_55, align 4
  %twice_55 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 55
  store i32 0, i32* %twice_55, align 4
  %mixed_55 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 55
  store i32 -8, i32* %mixed_55, align 4
  %later_55 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 55
  store i32 -7, i32* %later_55, align 4
  %again_55 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 55
  store i32 0, i32* %again_55, align 4
  %half_55 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 55
  store i32 0, i32* %half_55, align 4
  %ints_56 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 56
  store i32 0, i32* %ints_56, align 4
  %twice_56 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 56
  store i32 0, i32* %twice_56, align 4
  %mixed_56 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 56
  store i32 1, i32* %mixed_56, align 4
  %later_56 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 56
  store i32 0, i32* %later_56, align 4
  %again_56 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 56
  store i32 3, i32* %again_56, align 4
  %half_56 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 56
  store i32 0, i32* %half_56, align 4
  %ints_57 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 57
  store i32 4, i32* %ints_57, align 4
  %twice_57 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 57
  store i32 5, i32* %twice_57, align 4
  %mixed_57 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 57
  store i32 0, i32* %mixed_57, align 4
  %later_57 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 57
  store i32 7, i32* %later_57, align 4
  %again_57 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 57
  store i32 8, i32* %again_57, align 4
  %half_57 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 57
  store i32 -5, i32* %half_57, align 4
  %ints_58 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 58
  store i32 -2, i32* %ints_58, align 4
  %twice_58 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 58
  store i32 -1, i32* %twice_58, align 4
  %mixed_58 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 58
  store i32 0, i32* %mixed_58, align 4
  %later_58 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 58
  store i32 1, i32* %later_58, align 4
  %again_58 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 58
  store i32 2, i32* %again_58, align 4
  %half_58 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 58
  store i32 8, i32* %half_58, align 4
  %ints_59 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 59
  store i32 -6, i32* %ints_59, align 4
  %twice_59 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 59
  store i32 0, i32* %twice_59, align 4
  %mixed_59 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 59
  store i32 -4, i32* %mixed_59, align 4
  %later_59 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 59
  store i32 -3, i32* %later_59, align 4
  %again_59 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 59
  store i32 0, i32* %again_59, align 4
  %half_59 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 59
  store i32 4, i32* %half_59, align 4
  %ints_60 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 60
  store i32 -8, i32* %ints_60, align 4
  %twice_60 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 60
  store i32 -7, i32* %twice_60, align 4
  %mixed_60 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 60
  store i32 0, i32* %mixed_60, align 4
  %later_60 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 60
  store i32 -5, i32* %later_60, align 4
  %again_60 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 60
  store i32 -4, i32* %again_60, align 4
  %half_60 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 60
  store i32 2, i32* %half_60, align 4
  %ints_61 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 61
  store i32 -2, i32* %ints_61, align 4
  %twice_61 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 61
  store i32 0, i32* %twice_61, align 4
  %mixed_61 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 61
  store i32 0, i32* %mixed_61, align 4
  %later_61 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 61
  store i32 1, i32* %later_61, align 4
  %again_61 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 61
  store i32 7, i32* %again_61, align 4
  %half_61 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 61
  store i32 8, i32* %half_61, align 4
  %ints_62 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 62
  store i32 0, i32* %ints_62, align 4
  %twice_62 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 62
  store i32 1, i32* %twice_62, align 4
  %mixed_62 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 62
  store i32 2, i32* %mixed_62, align 4
  %later_62 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 62
  store i32 0, i32* %later_62, align 4
  %again_62 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 62
  store i32 9, i32* %again_62, align 4
  %half_62 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 62
  store i32 0, i32* %half_62, align 4
  %ints_63 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 63
  store i32 0, i32* %ints_63, align 4
  %twice_63 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 63
  store i32 -8, i32* %twice_63, align 4
  %mixed_63 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 63
  store i32 -7, i32* %mixed_63, align 4
  %later_63 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 63
  store i32 0, i32* %later_63, align 4
  %again_63 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 63
  store i32 0, i32* %again_63, align 4
  %half_63 = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 63
  store i32 0, i32* %half_63, align 4
  %ints_64 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 64
  store i32 3, i32* %ints_64, align 4
  %twice_64 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 64
  store i32 4, i32* %twice_64, align 4
  %mixed_64 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 64
  store i32 0, i32* %mixed_64, align 4
  %later_64 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 64
  store i32 6, i32* %later_64, align 4
  %again_64 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 64
  store i32 0, i32* %again_64, align 4
  %ints_65 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 65
  store i32 0, i32* %ints_65, align 4
  %twice_65 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 65
  store i32 -1, i32* %twice_65, align 4
  %mixed_65 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 65
  store i32 0, i32* %mixed_65, align 4
  %later_65 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 65
  store i32 0, i32* %later_65, align 4
  %again_65 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 65
  store i32 7, i32* %again_65, align 4
  %ints_66 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 66
  store i32 0, i32* %ints_66, align 4
  %twice_66 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 66
  store i32 -4, i32* %twice_66, align 4
  %mixed_66 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 66
  store i32 -3, i32* %mixed_66, align 4
  %later_66 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 66
  store i32 0, i32* %later_66, align 4
  %again_66 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 66
  store i32 4, i32* %again_66, align 4
  %ints_67 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 67
  store i32 -6, i32* %ints_67, align 4
  %twice_67 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 67
  store i32 -5, i32* %twice_67, align 4
  %mixed_67 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 67
  store i32 0, i32* %mixed_67, align 4
  %later_67 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 67
  store i32 -3, i32* %later_67, align 4
  %again_67 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 67
  store i32 0, i32* %again_67, align 4
  %ints_68 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 68
  store i32 0, i32* %ints_68, align 4
  %twice_68 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 68
  store i32 -4, i32* %twice_68, align 4
  %mixed_68 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 68
  store i32 -3, i32* %mixed_68, align 4
  %later_68 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 68
  store i32 0, i32* %later_68, align 4
  %again_68 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 68
  store i32 4, i32* %again_68, align 4
  %ints_69 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 69
  store i32 4, i32* %ints_69, align 4
  %twice_69 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 69
  store i32 5, i32* %twice_69, align 4
  %mixed_69 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 69
  store i32 0, i32* %mixed_69, align 4
  %later_69 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 69
  store i32 7, i32* %later_69, align 4
  %again_69 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 69
  store i32 0, i32* %again_69, align 4
  %ints_70 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 70
  store i32 9, i32* %ints_70, align 4
  %twice_70 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 70
  store i32 0, i32* %twice_70, align 4
  %mixed_70 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 70
  store i32 -8, i32* %mixed_70, align 4
  %later_70 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 70
  store i32 -7, i32* %later_70, align 4
  %again_70 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 70
  store i32 -1, i32* %again_70, align 4
  %ints_71 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 71
  store i32 3, i32* %ints_71, align 4
  %twice_71 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 71
  store i32 0, i32* %twice_71, align 4
  %mixed_71 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 71
  store i32 5, i32* %mixed_71, align 4
  %later_71 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 71
  store i32 6, i32* %later_71, align 4
  %again_71 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 71
  store i32 -7, i32* %again_71, align 4
  %ints_72 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 72
  store i32 0, i32* %ints_72, align 4
  %twice_72 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 72
  store i32 0, i32* %twice_72, align 4
  %mixed_72 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 72
  store i32 1, i32* %mixed_72, align 4
  %later_72 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 72
  store i32 0, i32* %later_72, align 4
  %again_72 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 72
  store i32 8, i32* %again_72, align 4
  %ints_73 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 73
  store i32 -3, i32* %ints_73, align 4
  %twice_73 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 73
  store i32 0, i32* %twice_73, align 4
  %mixed_73 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 73
  store i32 -1, i32* %mixed_73, align 4
  %later_73 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 73
  store i32 0, i32* %later_73, align 4
  %again_73 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 73
  store i32 6, i32* %again_73, align 4
  %ints_74 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 74
  store i32 0, i32* %ints_74, align 4
  %twice_74 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 74
  store i32 4, i32* %twice_74, align 4
  %mixed_74 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 74
  store i32 5, i32* %mixed_74, align 4
  %later_74 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 74
  store i32 -8, i32* %later_74, align 4
  %again_74 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 74
  store i32 -7, i32* %again_74, align 4
  %ints_75 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 75
  store i32 5, i32* %ints_75, align 4
  %twice_75 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 75
  store i32 6, i32* %twice_75, align 4
  %mixed_75 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 75
  store i32 0, i32* %mixed_75, align 4
  %later_75 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 75
  store i32 -6, i32* %later_75, align 4
  %again_75 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 75
  store i32 0, i32* %again_75, align 4
  %ints_76 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 76
  store i32 -4, i32* %ints_76, align 4
  %twice_76 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 76
  store i32 -3, i32* %twice_76, align 4
  %mixed_76 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 76
  store i32 0, i32* %mixed_76, align 4
  %later_76 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 76
  store i32 4, i32* %later_76, align 4
  %again_76 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 76
  store i32 0, i32* %again_76, align 4
  %ints_77 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 77
  store i32 8, i32* %ints_77, align 4
  %twice_77 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 77
  store i32 0, i32* %twice_77, align 4
  %mixed_77 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 77
  store i32 -9, i32* %mixed_77, align 4
  %later_77 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 77
  store i32 0, i32* %later_77, align 4
  %again_77 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 77
  store i32 -2, i32* %again_77, align 4
  %ints_78 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 78
  store i32 3, i32* %ints_78, align 4
  %twice_78 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 78
  store i32 4, i32* %twice_78, align 4
  %mixed_78 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 78
  store i32 0, i32* %mixed_78, align 4
  %later_78 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 78
  store i32 -8, i32* %later_78, align 4
  %again_78 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 78
  store i32 0, i32* %again_78, align 4
  %ints_79 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 79
  store i32 0, i32* %ints_79, align 4
  %twice_79 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 79
  store i32 1, i32* %twice_79, align 4
  %mixed_79 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 79
  store i32 0, i32* %mixed_79, align 4
  %later_79 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 79
  store i32 8, i32* %later_79, align 4
  %again_79 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 79
  store i32 0, i32* %again_79, align 4
  %ints_80 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 80
  store i32 -1, i32* %ints_80, align 4
  %twice_80 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 80
  store i32 0, i32* %twice_80, align 4
  %mixed_80 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 80
  store i32 1, i32* %mixed_80, align 4
  %later_80 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 80
  store i32 0, i32* %later_80, align 4
  %again_80 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 80
  store i32 8, i32* %again_80, align 4
  %ints_81 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 81
  store i32 0, i32* %ints_81, align 4
  %twice_81 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 81
  store i32 1, i32* %twice_81, align 4
  %mixed_81 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 81
  store i32 0, i32* %mixed_81, align 4
  %later_81 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 81
  store i32 8, i32* %later_81, align 4
  %again_81 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 81
  store i32 0, i32* %again_81, align 4
  %ints_82 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 82
  store i32 9, i32* %ints_82, align 4
  %twice_82 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 82
  store i32 0, i32* %twice_82, align 4
  %mixed_82 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 82
  store i32 -8, i32* %mixed_82, align 4
  %later_82 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 82
  store i32 0, i32* %later_82, align 4
  %again_82 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 82
  store i32 -1, i32* %again_82, align 4
  %ints_83 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 83
  store i32 0, i32* %ints_83, align 4
  %twice_83 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 83
  store i32 -4, i32* %twice_83, align 4
  %mixed_83 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 83
  store i32 -3, i32* %mixed_83, align 4
  %later_83 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 83
  store i32 3, i32* %later_83, align 4
  %again_83 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 83
  store i32 4, i32* %again_83, align 4
  %ints_84 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 84
  store i32 0, i32* %ints_84, align 4
  %twice_84 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 84
  store i32 9, i32* %twice_84, align 4
  %mixed_84 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 84
  store i32 -9, i32* %mixed_84, align 4
  %later_84 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 84
  store i32 -3, i32* %later_84, align 4
  %again_84 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 84
  store i32 -2, i32* %again_84, align 4
  %ints_85 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 85
  store i32 4, i32* %ints_85, align 4
  %twice_85 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 85
  store i32 5, i32* %twice_85, align 4
  %mixed_85 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 85
  store i32 0, i32* %mixed_85, align 4
  %later_85 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 85
  store i32 -7, i32* %later_85, align 4
  %again_85 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 85
  store i32 0, i32* %again_85, align 4
  %ints_86 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 86
  store i32 0, i32* %ints_86, align 4
  %twice_86 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 86
  store i32 3, i32* %twice_86, align 4
  %mixed_86 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 86
  store i32 4, i32* %mixed_86, align 4
  %later_86 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 86
  store i32 -9, i32* %later_86, align 4
  %again_86 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 86
  store i32 -8, i32* %again_86, align 4
  %ints_87 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 87
  store i32 8, i32* %ints_87, align 4
  %twice_87 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 87
  store i32 9, i32* %twice_87, align 4
  %mixed_87 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 87
  store i32 -4, i32* %mixed_87, align 4
  %later_87 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 87
  store i32 -3, i32* %later_87, align 4
  %again_87 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 87
  store i32 0, i32* %again_87, align 4
  %ints_88 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 88
  store i32 -9, i32* %ints_88, align 4
  %twice_88 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 88
  store i32 0, i32* %twice_88, align 4
  %mixed_88 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 88
  store i32 -2, i32* %mixed_88, align 4
  %later_88 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 88
  store i32 0, i32* %later_88, align 4
  %again_88 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 88
  store i32 0, i32* %again_88, align 4
  %ints_89 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 89
  store i32 1, i32* %ints_89, align 4
  %twice_89 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 89
  store i32 0, i32* %twice_89, align 4
  %mixed_89 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 89
  store i32 8, i32* %mixed_89, align 4
  %later_89 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 89
  store i32 0, i32* %later_89, align 4
  %again_89 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 89
  store i32 -9, i32* %again_89, align 4
  %ints_90 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 90
  store i32 0, i32* %ints_90, align 4
  %twice_90 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 90
  store i32 -5, i32* %twice_90, align 4
  %mixed_90 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 90
  store i32 0, i32* %mixed_90, align 4
  %later_90 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 90
  store i32 2, i32* %later_90, align 4
  %again_90 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 90
  store i32 3, i32* %again_90, align 4
  %ints_91 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 91
  store i32 8, i32* %ints_91, align 4
  %twice_91 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 91
  store i32 0, i32* %twice_91, align 4
  %mixed_91 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 91
  store i32 -4, i32* %mixed_91, align 4
  %later_91 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 91
  store i32 0, i32* %later_91, align 4
  %again_91 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 91
  store i32 -2, i32* %again_91, align 4
  %ints_92 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 92
  store i32 5, i32* %ints_92, align 4
  %twice_92 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 92
  store i32 0, i32* %twice_92, align 4
  %mixed_92 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 92
  store i32 -7, i32* %mixed_92, align 4
  %later_92 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 92
  store i32 0, i32* %later_92, align 4
  %again_92 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 92
  store i32 -5, i32* %again_92, align 4
  %ints_93 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 93
  store i32 0, i32* %ints_93, align 4
  %twice_93 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 93
  store i32 5, i32* %twice_93, align 4
  %mixed_93 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 93
  store i32 0, i32* %mixed_93, align 4
  %later_93 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 93
  store i32 -7, i32* %later_93, align 4
  %again_93 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 93
  store i32 -6, i32* %again_93, align 4
  %ints_94 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 94
  store i32 5, i32* %ints_94, align 4
  %twice_94 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 94
  store i32 0, i32* %twice_94, align 4
  %mixed_94 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 94
  store i32 -7, i32* %mixed_94, align 4
  %later_94 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 94
  store i32 0, i32* %later_94, align 4
  %again_94 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 94
  store i32 -5, i32* %again_94, align 4
  %ints_95 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 95
  store i32 0, i32* %ints_95, align 4
  %twice_95 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 95
  store i32 -4, i32* %twice_95, align 4
  %mixed_95 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 95
  store i32 0, i32* %mixed_95, align 4
  %later_95 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 95
  store i32 3, i32* %later_95, align 4
  %again_95 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 95
  store i32 4, i32* %again_95, align 4
  %ints_96 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 96
  store i32 0, i32* %ints_96, align 4
  %twice_96 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 96
  store i32 1, i32* %twice_96, align 4
  %mixed_96 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 96
  store i32 7, i32* %mixed_96, align 4
  %later_96 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 96
  store i32 8, i32* %later_96, align 4
  %again_96 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 96
  store i32 0, i32* %again_96, align 4
  %ints_97 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 97
  store i32 -6, i32* %ints_97, align 4
  %twice_97 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 97
  store i32 -5, i32* %twice_97, align 4
  %mixed_97 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 97
  store i32 1, i32* %mixed_97, align 4
  %later_97 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 97
  store i32 2, i32* %later_97, align 4
  %again_97 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 97
  store i32 0, i32* %again_97, align 4
  %ints_98 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 98
  store i32 9, i32* %ints_98, align 4
  %twice_98 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 98
  store i32 0, i32* %twice_98, align 4
  %mixed_98 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 98
  store i32 -3, i32* %mixed_98, align 4
  %later_98 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 98
  store i32 0, i32* %later_98, align 4
  %again_98 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 98
  store i32 -1, i32* %again_98, align 4
  %ints_99 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 99
  store i32 7, i32* %ints_99, align 4
  %twice_99 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 99
  store i32 8, i32* %twice_99, align 4
  %mixed_99 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 99
  store i32 -5, i32* %mixed_99, align 4
  %later_99 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 99
  store i32 -4, i32* %later_99, align 4
  %again_99 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 99
  store i32 0, i32* %again_99, align 4
  %ints_100 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 100
  store i32 -6, i32* %ints_100, align 4
  %twice_100 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 100
  store i32 0, i32* %twice_100, align 4
  %mixed_100 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 100
  store i32 %y, i32* %mixed_100, align 4
  %later_100 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 100
  store i32 0, i32* %later_100, align 4
  %ints_101 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 101
  store i32 0, i32* %ints_101, align 4
  %twice_101 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 101
  store i32 2, i32* %twice_101, align 4
  %mixed_101 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 101
  store i32 0, i32* %mixed_101, align 4
  %later_101 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 101
  store i32 4, i32* %later_101, align 4
  %ints_102 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 102
  store i32 0, i32* %ints_102, align 4
  %twice_102 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 102
  store i32 -7, i32* %twice_102, align 4
  %mixed_102 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 102
  store i32 0, i32* %mixed_102, align 4
  %later_102 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 102
  store i32 -5, i32* %later_102, align 4
  %ints_103 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 103
  store i32 -1, i32* %ints_103, align 4
  %twice_103 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 103
  store i32 0, i32* %twice_103, align 4
  %mixed_103 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 103
  store i32 6, i32* %mixed_103, align 4
  %later_103 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 103
  store i32 7, i32* %later_103, align 4
  %ints_104 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 104
  store i32 0, i32* %ints_104, align 4
  %twice_104 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 104
  store i32 0, i32* %twice_104, align 4
  %mixed_104 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 104
  store i32 0, i32* %mixed_104, align 4
  %later_104 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 104
  store i32 2, i32* %later_104, align 4
  %ints_105 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 105
  store i32 0, i32* %ints_105, align 4
  %twice_105 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 105
  store i32 -3, i32* %twice_105, align 4
  %mixed_105 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 105
  store i32 0, i32* %mixed_105, align 4
  %later_105 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 105
  store i32 -1, i32* %later_105, align 4
  %ints_106 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 106
  store i32 9, i32* %ints_106, align 4
  %twice_106 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 106
  store i32 0, i32* %twice_106, align 4
  %mixed_106 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 106
  store i32 -3, i32* %mixed_106, align 4
  %later_106 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 106
  store i32 -2, i32* %later_106, align 4
  %ints_107 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 107
  store i32 0, i32* %ints_107, align 4
  %twice_107 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 107
  store i32 -3, i32* %twice_107, align 4
  %mixed_107 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 107
  store i32 0, i32* %mixed_107, align 4
  %later_107 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 107
  store i32 -1, i32* %later_107, align 4
  %ints_108 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 108
  store i32 0, i32* %ints_108, align 4
  %twice_108 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 108
  store i32 0, i32* %twice_108, align 4
  %mixed_108 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 108
  store i32 7, i32* %mixed_108, align 4
  %later_108 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 108
  store i32 8, i32* %later_108, align 4
  %ints_109 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 109
  store i32 5, i32* %ints_109, align 4
  %twice_109 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 109
  store i32 -8, i32* %twice_109, align 4
  %mixed_109 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 109
  store i32 -7, i32* %mixed_109, align 4
  %later_109 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 109
  store i32 0, i32* %later_109, align 4
  %ints_110 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 110
  store i32 -1, i32* %ints_110, align 4
  %twice_110 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 110
  store i32 5, i32* %twice_110, align 4
  %mixed_110 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 110
  store i32 6, i32* %mixed_110, align 4
  %later_110 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 110
  store i32 0, i32* %later_110, align 4
  %ints_111 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 111
  store i32 0, i32* %ints_111, align 4
  %twice_111 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 111
  store i32 1, i32* %twice_111, align 4
  %mixed_111 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 111
  store i32 0, i32* %mixed_111, align 4
  %later_111 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 111
  store i32 3, i32* %later_111, align 4
  %ints_112 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 112
  store i32 -7, i32* %ints_112, align 4
  %twice_112 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 112
  store i32 -1, i32* %twice_112, align 4
  %mixed_112 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 112
  store i32 0, i32* %mixed_112, align 4
  %later_112 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 112
  store i32 0, i32* %later_112, align 4
  %ints_113 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 113
  store i32 0, i32* %ints_113, align 4
  %twice_113 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 113
  store i32 5, i32* %twice_113, align 4
  %mixed_113 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 113
  store i32 0, i32* %mixed_113, align 4
  %later_113 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 113
  store i32 7, i32* %later_113, align 4
  %ints_114 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 114
  store i32 6, i32* %ints_114, align 4
  %twice_114 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 114
  store i32 0, i32* %twice_114, align 4
  %mixed_114 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 114
  store i32 8, i32* %mixed_114, align 4
  %later_114 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 114
  store i32 9, i32* %later_114, align 4
  %ints_115 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 115
  store i32 -3, i32* %ints_115, align 4
  %twice_115 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 115
  store i32 0, i32* %twice_115, align 4
  %mixed_115 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 115
  store i32 -1, i32* %mixed_115, align 4
  %later_115 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 115
  store i32 0, i32* %later_115, align 4
  %ints_116 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 116
  store i32 0, i32* %ints_116, align 4
  %twice_116 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 116
  store i32 -9, i32* %twice_116, align 4
  %mixed_116 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 116
  store i32 -8, i32* %mixed_116, align 4
  %later_116 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 116
  store i32 0, i32* %later_116, align 4
  %ints_117 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 117
  store i32 4, i32* %ints_117, align 4
  %twice_117 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 117
  store i32 0, i32* %twice_117, align 4
  %mixed_117 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 117
  store i32 6, i32* %mixed_117, align 4
  %later_117 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 117
  store i32 7, i32* %later_117, align 4
  %ints_118 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 118
  store i32 1, i32* %ints_118, align 4
  %twice_118 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 118
  store i32 0, i32* %twice_118, align 4
  %mixed_118 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 118
  store i32 3, i32* %mixed_118, align 4
  %later_118 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 118
  store i32 4, i32* %later_118, align 4
  %ints_119 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 119
  store i32 0, i32* %ints_119, align 4
  %twice_119 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 119
  store i32 1, i32* %twice_119, align 4
  %mixed_119 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 119
  store i32 2, i32* %mixed_119, align 4
  %later_119 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 119
  store i32 0, i32* %later_119, align 4
  %ints_120 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 120
  store i32 1, i32* %ints_120, align 4
  %twice_120 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 120
  store i32 0, i32* %twice_120, align 4
  %mixed_120 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 120
  store i32 3, i32* %mixed_120, align 4
  %later_120 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 120
  store i32 4, i32* %later_120, align 4
  %ints_121 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 121
  store i32 0, i32* %ints_121, align 4
  %twice_121 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 121
  store i32 -8, i32* %twice_121, align 4
  %mixed_121 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 121
  store i32 -7, i32* %mixed_121, align 4
  %later_121 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 121
  store i32 0, i32* %later_121, align 4
  %ints_122 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 122
  store i32 -4, i32* %ints_122, align 4
  %twice_122 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 122
  store i32 -3, i32* %twice_122, align 4
  %mixed_122 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 122
  store i32 0, i32* %mixed_122, align 4
  %later_122 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 122
  store i32 -1, i32* %later_122, align 4
  %ints_123 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 123
  store i32 9, i32* %ints_123, align 4
  %twice_123 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 123
  store i32 -9, i32* %twice_123, align 4
  %mixed_123 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 123
  store i32 0, i32* %mixed_123, align 4
  %later_123 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 123
  store i32 -7, i32* %later_123, align 4
  %ints_124 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 124
  store i32 5, i32* %ints_124, align 4
  %twice_124 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 124
  store i32 0, i32* %twice_124, align 4
  %mixed_124 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 124
  store i32 7, i32* %mixed_124, align 4
  %later_124 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 124
  store i32 8, i32* %later_124, align 4
  %ints_125 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 125
  store i32 3, i32* %ints_125, align 4
  %twice_125 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 125
  store i32 4, i32* %twice_125, align 4
  %mixed_125 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 125
  store i32 0, i32* %mixed_125, align 4
  %later_125 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 125
  store i32 6, i32* %later_125, align 4
  %ints_126 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 126
  store i32 9, i32* %ints_126, align 4
  %twice_126 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 126
  store i32 0, i32* %twice_126, align 4
  %mixed_126 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 126
  store i32 -8, i32* %mixed_126, align 4
  %later_126 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 126
  store i32 -7, i32* %later_126, align 4
  %ints_127 = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 127
  store i32 0, i32* %ints_127, align 4
  %twice_127 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 127
  store i32 -7, i32* %twice_127, align 4
  %mixed_127 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 127
  store i32 -6, i32* %mixed_127, align 4
  %later_127 = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 127
  store i32 0, i32* %later_127, align 4
  %floats_0 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 0
  store float -1.000000e+00, float* %floats_0, align 4
  %floats_1 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 1
  store float -2.500000e+00, float* %floats_1, align 4
  %floats_2 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 2
  store float -3.000000e+00, float* %floats_2, align 4
  %floats_3 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 3
  store float -2.500000e+00, float* %floats_3, align 4
  %floats_4 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 4
  store float 2.000000e+00, float* %floats_4, align 4
  %floats_5 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 5
  store float 0.000000e+00, float* %floats_5, align 4
  %floats_6 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 6
  store float 0.000000e+00, float* %floats_6, align 4
  %floats_7 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 7
  store float -5.000000e-01, float* %floats_7, align 4
  %floats_8 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 8
  store float 0.000000e+00, float* %floats_8, align 4
  %floats_9 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 9
  store float 1.500000e+00, float* %floats_9, align 4
  %floats_10 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 10
  store float 2.500000e+00, float* %floats_10, align 4
  %floats_11 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 11
  store float -2.000000e+00, float* %floats_11, align 4
  %floats_12 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 12
  store float 0.000000e+00, float* %floats_12, align 4
  %floats_13 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 13
  store float 1.500000e+00, float* %floats_13, align 4
  %floats_14 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 14
  store float 0.000000e+00, float* %floats_14, align 4
  %floats_15 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 15
  store float 0.000000e+00, float* %floats_15, align 4
  %floats_16 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 16
  store float 0.000000e+00, float* %floats_16, align 4
  %floats_17 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 17
  store float 0.000000e+00, float* %floats_17, align 4
  %floats_18 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 18
  store float -2.500000e+00, float* %floats_18, align 4
  %floats_19 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 19
  store float 4.000000e+00, float* %floats_19, align 4
  %floats_20 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 20
  store float 2.000000e+00, float* %floats_20, align 4
  %floats_21 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 21
  store float 1.000000e+00, float* %floats_21, align 4
  %floats_22 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 22
  store float 4.000000e+00, float* %floats_22, align 4
  %floats_23 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 23
  store float 0.000000e+00, float* %floats_23, align 4
  %floats_24 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 24
  store float 0.000000e+00, float* %floats_24, align 4
  %floats_25 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 25
  store float -3.000000e+00, float* %floats_25, align 4
  %floats_26 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 26
  store float 0.000000e+00, float* %floats_26, align 4
  %floats_27 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 27
  store float 0.000000e+00, float* %floats_27, align 4
  %floats_28 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 28
  store float 2.000000e+00, float* %floats_28, align 4
  %floats_29 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 29
  store float 0.000000e+00, float* %floats_29, align 4
  %floats_30 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 30
  store float -2.500000e+00, float* %floats_30, align 4
  %floats_31 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 31
  store float 0.000000e+00, float* %floats_31, align 4
  %floats_32 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 32
  store float -3.000000e+00, float* %floats_32, align 4
  %floats_33 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 33
  store float 0.000000e+00, float* %floats_33, align 4
  %floats_34 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 34
  store float 0.000000e+00, float* %floats_34, align 4
  %floats_35 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 35
  store float -5.000000e-01, float* %floats_35, align 4
  %floats_36 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 36
  store float 5.000000e-01, float* %floats_36, align 4
  %floats_37 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 37
  store float -4.000000e+00, float* %floats_37, align 4
  %floats_38 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 38
  store float 0.000000e+00, float* %floats_38, align 4
  %floats_39 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 39
  store float -5.000000e-01, float* %floats_39, align 4
  %floats_40 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 40
  store float -2.000000e+00, float* %floats_40, align 4
  %floats_41 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 41
  store float 0.000000e+00, float* %floats_41, align 4
  %floats_42 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 42
  store float -2.000000e+00, float* %floats_42, align 4
  %floats_43 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 43
  store float 0.000000e+00, float* %floats_43, align 4
  %floats_44 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 44
  store float -4.500000e+00, float* %floats_44, align 4
  %floats_45 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 45
  store float 2.000000e+00, float* %floats_45, align 4
  %floats_46 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 46
  store float 0.000000e+00, float* %floats_46, align 4
  %floats_47 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 47
  store float -1.000000e+00, float* %floats_47, align 4
  %floats_48 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 48
  store float 2.000000e+00, float* %floats_48, align 4
  %floats_49 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 49
  store float 0.000000e+00, float* %floats_49, align 4
  %floats_50 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 50
  store float 0.000000e+00, float* %floats_50, align 4
  %floats_51 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 51
  store float 4.500000e+00, float* %floats_51, align 4
  %floats_52 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 52
  store float 0.000000e+00, float* %floats_52, align 4
  %floats_53 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 53
  store float 0.000000e+00, float* %floats_53, align 4
  %floats_54 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 54
  store float 0.000000e+00, float* %floats_54, align 4
  %floats_55 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 55
  store float 0.000000e+00, float* %floats_55, align 4
  %floats_56 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 56
  store float -4.500000e+00, float* %floats_56, align 4
  %floats_57 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 57
  store float -2.000000e+00, float* %floats_57, align 4
  %floats_58 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 58
  store float 4.500000e+00, float* %floats_58, align 4
  %floats_59 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 59
  store float 0.000000e+00, float* %floats_59, align 4
  %floats_60 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 60
  store float 1.500000e+00, float* %floats_60, align 4
  %floats_61 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 61
  store float 0.000000e+00, float* %floats_61, align 4
  %floats_62 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 62
  store float -4.000000e+00, float* %floats_62, align 4
  %floats_63 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 63
  store float 1.000000e+00, float* %floats_63, align 4
  %floats_64 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 64
  store float -2.500000e+00, float* %floats_64, align 4
  %floats_65 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 65
  store float 4.500000e+00, float* %floats_65, align 4
  %floats_66 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 66
  store float 3.000000e+00, float* %floats_66, align 4
  %floats_67 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 67
  store float 2.500000e+00, float* %floats_67, align 4
  %floats_68 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 68
  store float 3.000000e+00, float* %floats_68, align 4
  %floats_69 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 69
  store float -2.000000e+00, float* %floats_69, align 4
  %floats_70 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 70
  store float 0.000000e+00, float* %floats_70, align 4
  %floats_71 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 71
  store float 0.000000e+00, float* %floats_71, align 4
  %floats_72 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 72
  store float -4.500000e+00, float* %floats_72, align 4
  %floats_73 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 73
  store float 0.000000e+00, float* %floats_73, align 4
  %floats_74 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 74
  store float -2.500000e+00, float* %floats_74, align 4
  %floats_75 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 75
  store float -1.500000e+00, float* %floats_75, align 4
  %floats_76 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 76
  store float 3.500000e+00, float* %floats_76, align 4
  %floats_77 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 77
  store float 0.000000e+00, float* %floats_77, align 4
  %floats_78 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 78
  store float -2.500000e+00, float* %floats_78, align 4
  %floats_79 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 79
  store float -4.000000e+00, float* %floats_79, align 4
  %floats_80 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 80
  store float 0.000000e+00, float* %floats_80, align 4
  %floats_81 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 81
  store float -4.000000e+00, float* %floats_81, align 4
  %floats_82 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 82
  store float 0.000000e+00, float* %floats_82, align 4
  %floats_83 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 83
  store float 3.000000e+00, float* %floats_83, align 4
  %floats_84 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 84
  store float 0.000000e+00, float* %floats_84, align 4
  %floats_85 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 85
  store float -2.000000e+00, float* %floats_85, align 4
  %floats_86 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 86
  store float -3.000000e+00, float* %floats_86, align 4
  %floats_87 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 87
  store float 0.000000e+00, float* %floats_87, align 4
  %floats_88 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 88
  store float 0.000000e+00, float* %floats_88, align 4
  %floats_89 = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 89
  store float 0.000000e+00, float* %floats_89, align 4
  %twice_b0 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 0
  store i32 -1, i32* %twice_b0, align 4
  %twice_b3 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 3
  store i32 -4, i32* %twice_b3, align 4
  %twice_b6 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 6
  store i32 4, i32* %twice_b6, align 4
  %twice_b9 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 9
  store i32 4, i32* %twice_b9, align 4
  %twice_b12 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 12
  store i32 9, i32* %twice_b12, align 4
  %twice_b15 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 15
  store i32 0, i32* %twice_b15, align 4
  %twice_b18 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 18
  store i32 -4, i32* %twice_b18, align 4
  %twice_b21 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 21
  store i32 0, i32* %twice_b21, align 4
  %twice_b24 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 24
  store i32 7, i32* %twice_b24, align 4
  %twice_b27 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 27
  store i32 -8, i32* %twice_b27, align 4
  %twice_b30 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 30
  store i32 0, i32* %twice_b30, align 4
  %twice_b33 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 33
  store i32 -4, i32* %twice_b33, align 4
  %twice_b36 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 36
  store i32 0, i32* %twice_b36, align 4
  %twice_b39 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 39
  store i32 0, i32* %twice_b39, align 4
  %twice_b42 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 42
  store i32 0, i32* %twice_b42, align 4
  %twice_b45 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 45
  store i32 5, i32* %twice_b45, align 4
  %twice_b48 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 48
  store i32 0, i32* %twice_b48, align 4
  %twice_b51 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 51
  store i32 -9, i32* %twice_b51, align 4
  %twice_b54 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 54
  store i32 1, i32* %twice_b54, align 4
  %twice_b57 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 57
  store i32 0, i32* %twice_b57, align 4
  %twice_b60 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 60
  store i32 0, i32* %twice_b60, align 4
  %twice_b63 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 63
  store i32 3, i32* %twice_b63, align 4
  %twice_b66 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 66
  store i32 7, i32* %twice_b66, align 4
  %twice_b69 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 69
  store i32 0, i32* %twice_b69, align 4
  %twice_b72 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 72
  store i32 -8, i32* %twice_b72, align 4
  %twice_b75 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 75
  store i32 0, i32* %twice_b75, align 4
  %twice_b78 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 78
  store i32 0, i32* %twice_b78, align 4
  %twice_b81 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 81
  store i32 0, i32* %twice_b81, align 4
  %twice_b84 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 84
  store i32 1, i32* %twice_b84, align 4
  %twice_b87 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 87
  store i32 0, i32* %twice_b87, align 4
  %twice_b90 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 90
  store i32 6, i32* %twice_b90, align 4
  %twice_b93 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 93
  store i32 -3, i32* %twice_b93, align 4
  %twice_b96 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 96
  store i32 0, i32* %twice_b96, align 4
  %twice_b99 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 99
  store i32 0, i32* %twice_b99, align 4
  %twice_b102 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 102
  store i32 -1, i32* %twice_b102, align 4
  %twice_b105 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 105
  store i32 3, i32* %twice_b105, align 4
  %twice_b108 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 108
  store i32 0, i32* %twice_b108, align 4
  %twice_b111 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 111
  store i32 7, i32* %twice_b111, align 4
  %twice_b114 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 114
  store i32 0, i32* %twice_b114, align 4
  %twice_b117 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 117
  store i32 0, i32* %twice_b117, align 4
  %twice_b120 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 120
  store i32 0, i32* %twice_b120, align 4
  %twice_b123 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 123
  store i32 -3, i32* %twice_b123, align 4
  %twice_b126 = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 126
  store i32 0, i32* %twice_b126, align 4
  %mixed_b41 = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 41
  store i32 5, i32* %mixed_b41, align 4
  %i100 = urem i32 %i, 100
  %old_at = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 %i100
  %old = load i32, i32* %old_at, align 4
  %again_b0 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 0
  store i32 0, i32* %again_b0, align 4
  %again_b2 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 2
  store i32 -4, i32* %again_b2, align 4
  %again_b4 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 4
  store i32 6, i32* %again_b4, align 4
  %again_b6 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 6
  store i32 5, i32* %again_b6, align 4
  %again_b8 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 8
  store i32 0, i32* %again_b8, align 4
  %again_b10 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 10
  store i32 -7, i32* %again_b10, align 4
  %again_b12 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 12
  store i32 0, i32* %again_b12, align 4
  %again_b14 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 14
  store i32 7, i32* %again_b14, align 4
  %again_b16 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 16
  store i32 7, i32* %again_b16, align 4
  %again_b18 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 18
  store i32 2, i32* %again_b18, align 4
  %again_b20 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 20
  store i32 -8, i32* %again_b20, align 4
  %again_b22 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 22
  store i32 -4, i32* %again_b22, align 4
  %again_b24 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 24
  store i32 0, i32* %again_b24, align 4
  %again_b26 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 26
  store i32 0, i32* %again_b26, align 4
  %again_b28 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 28
  store i32 -8, i32* %again_b28, align 4
  %again_b30 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 30
  store i32 2, i32* %again_b30, align 4
  %again_b32 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 32
  store i32 1, i32* %again_b32, align 4
  %again_b34 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 34
  store i32 -5, i32* %again_b34, align 4
  %again_b36 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 36
  store i32 3, i32* %again_b36, align 4
  %again_b38 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 38
  store i32 6, i32* %again_b38, align 4
  %again_b40 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 40
  store i32 -2, i32* %again_b40, align 4
  %again_b42 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 42
  store i32 -2, i32* %again_b42, align 4
  %again_b44 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 44
  store i32 0, i32* %again_b44, align 4
  %again_b46 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 46
  store i32 2, i32* %again_b46, align 4
  %again_b48 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 48
  store i32 6, i32* %again_b48, align 4
  %again_b50 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 50
  store i32 -1, i32* %again_b50, align 4
  %again_b52 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 52
  store i32 6, i32* %again_b52, align 4
  %again_b54 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 54
  store i32 0, i32* %again_b54, align 4
  %again_b56 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 56
  store i32 0, i32* %again_b56, align 4
  %again_b58 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 58
  store i32 -8, i32* %again_b58, align 4
  %again_b60 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 60
  store i32 5, i32* %again_b60, align 4
  %again_b62 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 62
  store i32 0, i32* %again_b62, align 4
  %again_b64 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 64
  store i32 -3, i32* %again_b64, align 4
  %again_b66 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 66
  store i32 0, i32* %again_b66, align 4
  %again_b68 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 68
  store i32 0, i32* %again_b68, align 4
  %again_b70 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 70
  store i32 3, i32* %again_b70, align 4
  %again_b72 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 72
  store i32 0, i32* %again_b72, align 4
  %again_b74 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 74
  store i32 0, i32* %again_b74, align 4
  %again_b76 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 76
  store i32 9, i32* %again_b76, align 4
  %again_b78 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 78
  store i32 -3, i32* %again_b78, align 4
  %again_b80 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 80
  store i32 -7, i32* %again_b80, align 4
  %again_b82 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 82
  store i32 3, i32* %again_b82, align 4
  %again_b84 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 84
  store i32 0, i32* %again_b84, align 4
  %again_b86 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 86
  store i32 0, i32* %again_b86, align 4
  %again_b88 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 88
  store i32 4, i32* %again_b88, align 4
  %again_b90 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 90
  store i32 0, i32* %again_b90, align 4
  %again_b92 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 92
  store i32 -1, i32* %again_b92, align 4
  %again_b94 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 94
  store i32 -1, i32* %again_b94, align 4
  %again_b96 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 96
  store i32 -6, i32* %again_b96, align 4
  %again_b98 = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 98
  store i32 3, i32* %again_b98, align 4
  %odd = and i32 %y, 1
  %go = icmp ne i32 %odd, 0
  br i1 %go, label %touch, label %look

touch:
  %z128 = and i32 %z, 127
  %later_z = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 %z128
  store i32 77, i32* %later_z, align 4
  br label %look

look:
  %i78 = urem i32 %i, 78
  %i90 = urem i32 %i, 90
  %i64 = and i32 %i, 63
  %i128 = and i32 %i, 127
  %r0_at = getelementptr inbounds [78 x i32], [78 x i32]* %near, i32 0, i32 %i78
  %r0 = load i32, i32* %r0_at, align 4
  %r1_at = getelementptr inbounds [128 x i32], [128 x i32]* %ints, i32 0, i32 %i128
  %r1 = load i32, i32* %r1_at, align 4
  %r2f_at = getelementptr inbounds [90 x float], [90 x float]* %floats, i32 0, i32 %i90
  %r2f = load float, float* %r2f_at, align 4
  %r2 = bitcast float %r2f to i32
  %r3_at = getelementptr inbounds [128 x i32], [128 x i32]* %twice, i32 0, i32 %i128
  %r3 = load i32, i32* %r3_at, align 4
  %r4_at = getelementptr inbounds [128 x i32], [128 x i32]* %mixed, i32 0, i32 %i128
  %r4 = load i32, i32* %r4_at, align 4
  %r5_at = getelementptr inbounds [128 x i32], [128 x i32]* %later, i32 0, i32 %i128
  %r5 = load i32, i32* %r5_at, align 4
  %new_at = getelementptr inbounds [100 x i32], [100 x i32]* %again, i32 0, i32 %i100
  %new = load i32, i32* %new_at, align 4
  %new16 = shl i32 %new, 16
  %old16 = and i32 %old, 65535
  %r6 = or i32 %new16, %old16
  %r7_at = getelementptr inbounds [128 x i32], [128 x i32]* %half, i32 0, i32 %i64
  %r7 = load i32, i32* %r7_at, align 4
  %out = shl i32 %3, 5
  %out2 = or i32 %out, 16
  call void @dx.op.bufferStore.i32(i32 69, %dx.types.Handle %1, i32 %out, i32 undef, i32 %r0, i32 %r1, i32 %r2, i32 %r3, i8 15)
  call void @dx.op.bufferStore.i32(i32 69, %dx.types.Handle %1, i32 %out2, i32 undef, i32 %r4, i32 %r5, i32 %r6, i32 %r7, i8 15)
  ret void
}

; Function Attrs: nounwind readnone
declare i32 @dx.op.threadId.i32(i32, i32) #0

; Function Attrs: nounwind readnone


; Function Attrs: nounwind readonly
declare %dx.types.Handle @dx.op.createHandle(i32, i8, i32, i32, i1) #1

; Function Attrs: nounwind readonly
declare %dx.types.ResRet.i32 @dx.op.bufferLoad.i32(i32, %dx.types.Handle, i32, i32) #1

; Function Attrs: nounwind
declare void @dx.op.bufferStore.i32(i32, %dx.types.Handle, i32, i32, i32, i32, i32, i32, i8) #2

attributes #0 = { nounwind readnone }
attributes #1 = { nounwind readonly }
attributes #2 = { nounwind }

!llvm.ident = !{!0}
!dx.version = !{!1}
!dx.valver = !{!2}
!dx.shaderModel = !{!3}
!dx.resources = !{!4}
!dx.entryPoints = !{!9}

!0 = !{!"dxcoob 1.9.2602.17 (21d28f727)"}
!1 = !{i32 1, i32 0}
!2 = !{i32 1, i32 9}
!3 = !{!"cs", i32 6, i32 0}
!4 = !{!5, !7, null, null}
!5 = !{!6}
!6 = !{i32 0, %struct.ByteAddressBuffer* undef, !"", i32 0, i32 0, i32 1, i32 11, i32 0, null}
!7 = !{!8}
!8 = !{i32 0, %struct.RWByteAddressBuffer* undef, !"", i32 0, i32 0, i32 1, i32 11, i1 false, i1 false, i1 false, null}
!9 = !{void ()* @main, !"main", null, !4, !10}
!10 = !{i32 0, i64 16, i32 4, !11}
!11 = !{i32 1, i32 1, i32 1}

