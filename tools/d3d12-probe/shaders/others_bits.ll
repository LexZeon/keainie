; SPDX-License-Identifier: MIT
; 微软的编译器不生成、别家（Mesa）到处用的几条指令：Ibfe、Ubfe、Bfi、IMul、UMul、UDiv、UAddc、USubb。底子是 others.hlsl 编出来的汇编，中间那段手写。
; 每组读四个数 a b c d，写 20 个：Ibfe(a,b,c)、Ubfe(a,b,c)、Bfi(a,b,c,d)、IMul、UMul、UDiv(c,d) 各两半、UAddc、USubb(c,d) 各带进位，再加几条宽和起点写死的
target datalayout = "e-m:e-p:32:32-i1:32-i8:32-i16:32-i32:32-i64:64-f16:32-f32:32-f64:64-n8:16:32:64"
target triple = "dxil-ms-dx"

%dx.types.Handle = type { i8* }
%dx.types.ResRet.i32 = type { i32, i32, i32, i32, i32 }
%dx.types.twoi32 = type { i32, i32 }
%dx.types.i32c = type { i32, i1 }
%struct.ByteAddressBuffer = type { i32 }
%struct.RWByteAddressBuffer = type { i32 }

define void @main() {
  %1 = call %dx.types.Handle @dx.op.createHandle(i32 57, i8 1, i32 0, i32 0, i1 false)  ; CreateHandle(resourceClass,rangeId,index,nonUniformIndex)
  %2 = call %dx.types.Handle @dx.op.createHandle(i32 57, i8 0, i32 0, i32 0, i1 false)  ; CreateHandle(resourceClass,rangeId,index,nonUniformIndex)
  %3 = call i32 @dx.op.threadId.i32(i32 93, i32 0)  ; ThreadId(component)
  %4 = shl i32 %3, 4
  %5 = call %dx.types.ResRet.i32 @dx.op.bufferLoad.i32(i32 68, %dx.types.Handle %2, i32 %4, i32 undef)  ; BufferLoad(srv,index,wot)
  %6 = extractvalue %dx.types.ResRet.i32 %5, 0
  %7 = extractvalue %dx.types.ResRet.i32 %5, 1
  %8 = extractvalue %dx.types.ResRet.i32 %5, 2
  %9 = extractvalue %dx.types.ResRet.i32 %5, 3
  %r101 = call i32 @dx.op.tertiary.i32(i32 51, i32 %6, i32 %7, i32 %8)
  %r102 = call i32 @dx.op.tertiary.i32(i32 52, i32 %6, i32 %7, i32 %8)
  %r103 = call i32 @dx.op.quaternary.i32(i32 53, i32 %6, i32 %7, i32 %8, i32 %9)
  %r104 = call %dx.types.twoi32 @dx.op.binaryWithTwoOuts.i32(i32 41, i32 %8, i32 %9)
  %r105 = extractvalue %dx.types.twoi32 %r104, 0
  %r106 = extractvalue %dx.types.twoi32 %r104, 1
  %r107 = call %dx.types.twoi32 @dx.op.binaryWithTwoOuts.i32(i32 42, i32 %8, i32 %9)
  %r108 = extractvalue %dx.types.twoi32 %r107, 0
  %r109 = extractvalue %dx.types.twoi32 %r107, 1
  %r110 = call %dx.types.twoi32 @dx.op.binaryWithTwoOuts.i32(i32 43, i32 %8, i32 %9)
  %r111 = extractvalue %dx.types.twoi32 %r110, 0
  %r112 = extractvalue %dx.types.twoi32 %r110, 1
  %r113 = call %dx.types.i32c @dx.op.binaryWithCarryOrBorrow.i32(i32 44, i32 %8, i32 %9)
  %r114 = extractvalue %dx.types.i32c %r113, 0
  %r115 = extractvalue %dx.types.i32c %r113, 1
  %r116 = zext i1 %r115 to i32
  %r117 = call %dx.types.i32c @dx.op.binaryWithCarryOrBorrow.i32(i32 45, i32 %8, i32 %9)
  %r118 = extractvalue %dx.types.i32c %r117, 0
  %r119 = extractvalue %dx.types.i32c %r117, 1
  %r120 = zext i1 %r119 to i32
  %r121 = call i32 @dx.op.tertiary.i32(i32 52, i32 8, i32 16, i32 %8)
  %r122 = call i32 @dx.op.tertiary.i32(i32 52, i32 31, i32 1, i32 %8)
  %r123 = call i32 @dx.op.tertiary.i32(i32 51, i32 5, i32 27, i32 %8)
  %r124 = call i32 @dx.op.tertiary.i32(i32 51, i32 0, i32 3, i32 %8)
  %r125 = call i32 @dx.op.quaternary.i32(i32 53, i32 16, i32 16, i32 %8, i32 %9)
  %base = mul i32 %3, 80
  %a0 = add i32 %base, 0
  call void @dx.op.bufferStore.i32(i32 69, %dx.types.Handle %1, i32 %a0, i32 undef, i32 %r101, i32 %r102, i32 %r103, i32 %r105, i8 15)
  %a4 = add i32 %base, 16
  call void @dx.op.bufferStore.i32(i32 69, %dx.types.Handle %1, i32 %a4, i32 undef, i32 %r106, i32 %r108, i32 %r109, i32 %r111, i8 15)
  %a8 = add i32 %base, 32
  call void @dx.op.bufferStore.i32(i32 69, %dx.types.Handle %1, i32 %a8, i32 undef, i32 %r112, i32 %r114, i32 %r116, i32 %r118, i8 15)
  %a12 = add i32 %base, 48
  call void @dx.op.bufferStore.i32(i32 69, %dx.types.Handle %1, i32 %a12, i32 undef, i32 %r120, i32 %r121, i32 %r122, i32 %r123, i8 15)
  %a16 = add i32 %base, 64
  call void @dx.op.bufferStore.i32(i32 69, %dx.types.Handle %1, i32 %a16, i32 undef, i32 %r124, i32 %r125, i32 0, i32 0, i8 15)
  ret void
}

; Function Attrs: nounwind readnone
declare i32 @dx.op.threadId.i32(i32, i32) #0

; Function Attrs: nounwind readnone
declare i32 @dx.op.tertiary.i32(i32, i32, i32, i32) #0

declare i32 @dx.op.quaternary.i32(i32, i32, i32, i32, i32) #0
declare %dx.types.twoi32 @dx.op.binaryWithTwoOuts.i32(i32, i32, i32) #0
declare %dx.types.i32c @dx.op.binaryWithCarryOrBorrow.i32(i32, i32, i32) #0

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
