; The bytes at %source lie at %target too, also where the two places overlap.
; Words are copied where both places are aligned for them, and single bytes otherwise.
; NAME is the symbol, WORD the integer of an address, BYTES its size and REST one byte less.

GROUP
define weak ptr @NAME(ptr %target, ptr %source, WORD %size) #0 MEMBER {
entry:
  %to = ptrtoint ptr %target to WORD
  %from = ptrtoint ptr %source to WORD
  %both = or WORD %to, %from
  %offset = and WORD %both, REST
  %aligned = icmp eq WORD %offset, 0
  %whole = and WORD %size, -BYTES
  %words = select i1 %aligned, WORD %whole, WORD 0
  %distance = sub WORD %to, %from
  ; The target does not begin inside the source, so no byte is written before it is read.
  %is_apart = icmp uge WORD %distance, %size
  br i1 %is_apart, label %up, label %down

up:
  %up.at = phi WORD [ 0, %entry ], [ %up.next, %up.word ]
  %up.more = icmp ult WORD %up.at, %words
  br i1 %up.more, label %up.word, label %end

up.word:
  %up.source = getelementptr i8, ptr %source, WORD %up.at
  %up.target = getelementptr i8, ptr %target, WORD %up.at
  %up.value = load WORD, ptr %up.source, align BYTES
  store WORD %up.value, ptr %up.target, align BYTES
  %up.next = add WORD %up.at, BYTES
  br label %up

end:
  %end.at = phi WORD [ %up.at, %up ], [ %end.next, %end.byte ]
  %end.more = icmp ult WORD %end.at, %size
  br i1 %end.more, label %end.byte, label %done

end.byte:
  %end.source = getelementptr i8, ptr %source, WORD %end.at
  %end.target = getelementptr i8, ptr %target, WORD %end.at
  %end.value = load i8, ptr %end.source, align 1
  store i8 %end.value, ptr %end.target, align 1
  %end.next = add WORD %end.at, 1
  br label %end

down:
  %down.at = phi WORD [ %size, %entry ], [ %down.next, %down.byte ]
  %down.more = icmp ugt WORD %down.at, %words
  br i1 %down.more, label %down.byte, label %begin

down.byte:
  %down.next = sub WORD %down.at, 1
  %down.source = getelementptr i8, ptr %source, WORD %down.next
  %down.target = getelementptr i8, ptr %target, WORD %down.next
  %down.value = load i8, ptr %down.source, align 1
  store i8 %down.value, ptr %down.target, align 1
  br label %down

begin:
  %begin.at = phi WORD [ %down.at, %down ], [ %begin.next, %begin.word ]
  %begin.more = icmp ne WORD %begin.at, 0
  br i1 %begin.more, label %begin.word, label %done

begin.word:
  %begin.next = sub WORD %begin.at, BYTES
  %begin.source = getelementptr i8, ptr %source, WORD %begin.next
  %begin.target = getelementptr i8, ptr %target, WORD %begin.next
  %begin.value = load WORD, ptr %begin.source, align BYTES
  store WORD %begin.value, ptr %begin.target, align BYTES
  br label %begin

done:
  ret ptr %target
}

attributes #0 = { nounwind "no-builtins" }
